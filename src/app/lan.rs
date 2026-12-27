//! Desktop host/client adapter. LAN hands run on each peer's own session like
//! controller hands (`hands::Actor`); screens still borrow host container code.
use super::{Container, Game, GameMode, gamepad::Body, hud::SlotRef};
use crate::crafting::Grid;
use crate::inventory::{Stack, components::Payload, stack_from_str, stack_to_string};
use crate::item::Item;
use crate::knockback;
use crate::world::{
    World,
    block::Block,
    chest::Chest,
    chunk::{ChunkData, chunk_of},
    terrain::{Dimension, Generation, Generator},
};
use glam::{DVec3, IVec3};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use voxelcraft::agent::{Agent, Command};
use voxelcraft::content::item_use::{UseAnimation, Using};
use voxelcraft::entity::player_model::ModelParts;
use voxelcraft::entity::player_skin::{ArmModel, PlayerSkin};
use voxelcraft::entity::{MobKind, motion};
use voxelcraft::interned;
use voxelcraft::lan::{Connection, Input, Listener, Packet};
use voxelcraft::session::hands::{Hand, PredictedUse};
use voxelcraft::session::stats::Custom;
use voxelcraft::simulation::damage::{Cause, DamageTag};

#[cfg(test)]
mod appearance_tests;
#[cfg(test)]
mod departure_tests;
#[cfg(test)]
mod dimension_tests;
#[cfg(test)]
mod display_tests;
mod inventory;
#[cfg(test)]
mod item_tests;
mod lectern;
#[cfg(test)]
mod menu_tests;
mod menus;
#[cfg(test)]
mod mod_event_tests;
mod mods;
mod pack_parts;
mod scoreboard_parts;
use voxelcraft::lan::maps;

/// What a LAN client's use button was doing when it sampled an input: the
/// part of a movement prediction that must replay as it was.
#[derive(Clone, Copy, Debug, Default)]
struct LanUse {
    eating: bool,
    drawing: bool,
    /// A raised shield, brush or off-hand item slowing movement.
    other_slow: bool,
    /// v1.0 gap track 6: a bundle being emptied by holding use.
    bundle: bool,
    /// v1.0 final Track F4: a blown goat horn held up.
    horn: bool,
}

/// Largest view distance (in 32-block chunks) a LAN host streams to clients.
pub(super) const LAN_VIEW_MAX: i32 = 8;
pub(super) const LAN_OUTSIDE_SLOT: u16 = u16::MAX;
/// v1.5 Track 6 (DEF-04): the most other players' skins a guest keeps.
const MAX_SKINS: usize = 64;
/// v1.7 Track 5: the most bytes of `/fillbiome` cells a snapshot carries.
const MAX_BIOME_EDIT_BYTES: usize = 64 * 1024;
const MAX_MOBS: usize = 256;

#[derive(Clone, Copy)]
struct SignRequest {
    cell: IVec3,
    front: bool,
    sent: bool,
}

pub(super) struct Peer {
    connection: Connection,
    profile: Option<String>,
    connected: Instant,
    input: Input,
    previous_buttons: u8,
    edges: Vec<(u8, bool)>,
    applied: u32,
    last_input: Instant,
    body: Body,
    open: bool,
    dimension: Dimension,
    pub(super) dead: bool,
    sent: BTreeMap<(i32, i32, i32), Arc<ChunkData>>,
    /// View distance the client asked for (chunks); the host streams at most its own.
    view: i32,
    /// A conversion can keep the uid while replacing the entire model.
    /// Only reuse looks for the same kind in the same level.
    looked: BTreeMap<u32, MobKind>,
    /// The respawn angle, held against the client's stale look input until
    /// its input reports that angle (it adopts it from the snapshot that
    /// shows the new respawn count) or a short timeout passes.
    look_override: Option<(f32, f32, Instant)>,
    /// The player's respawn count when last driven, to notice respawns.
    respawns: Option<u32>,
    /// The sign and wood entity version, and where the player stood, when
    /// this client last got its signs, shelves and chiseled bookshelves.
    wood_sent: Option<(u64, DVec3)>,
    /// Only this side is open for editing (`playerWhoMayEdit`), once.
    sign_edit: Option<SignRequest>,
    /// Keep counting even after the editor is closed.
    sign_serial: u32,
    /// v1.13 Track 4: counts the mod menus opened for this client, and the
    /// last of them it says it is looking at.
    menu_serial: u32,
    menu_shown: u32,
    /// A held book to open once the inventory arrives, and its serial.
    book_open: (Option<usize>, u32),
    lectern: lectern::Sender,
    /// The numbered screen whose jigsaw this player can edit once.
    jigsaw_edit: Option<super::jigsaw_edit::Target>,
    /// v1.5 Track 4: a command block edit screen this client should open,
    /// with what it shows, numbered like `sign_edit`.
    command_edit: Option<(Value, u32)>,
    structure_edit: Option<super::structure_block_edit::Request>,
    structure_serial: u32,
    /// v0.18 Track 5: the recipe book revision this client last got.
    recipe_book_sent: Option<u32>,
    /// v1.4 Track 3: the advancement revision this client last got.
    advancements_sent: Option<u32>,
    /// v1.5 Track 2: the scoreboard revision this client last got.
    scoreboard_sent: Option<u64>,
    /// v1.6 Track 5: a scoreboard too large for a snapshot, going in parts.
    scoreboard_parts: scoreboard_parts::Sender,
    /// v1.7 Track 1: the host's data pack recipes and advancements, going
    /// in parts after each install.
    pack_parts: pack_parts::Sender,
    /// v1.4 Track 1: this client waits for its statistics.
    statistics_wanted: bool,
    inventory: inventory::Sender,
    /// v1.0 second gap round R7 (GEN-06): the maps this client has.
    maps: maps::Sent,
    /// v1.2 Track 5 (BLD-05a): an overlay message for the next snapshot
    /// (Java's `sendOverlayMessage`, the "… is locked!" of a lock).
    overlay: Option<String>,
    /// One GUARDIAN_ELDER_EFFECT, with the level and whether to play
    /// its sound. Kept until a snapshot fits.
    pub(super) elder_curse: Option<(Dimension, bool)>,
    /// v1.4 Track 5: titles, sounds and turns from commands for this player
    /// alone, for the next snapshot.
    shown: Vec<Value>,
    /// v1.2 Track 5 (BLD-05b): the pot records this client last got
    /// (`World::pots_near`), resent only when they change.
    pots_sent: Option<String>,
    /// The food on campfires and the mobs in cages this client was last
    /// told of (`World::campfires_near`, `World::cages_near`'s key).
    fires_sent: Option<Value>,
    cages_sent: Option<Value>,
    /// v1.5 Track 6 (DEF-04): the skins this client has, by player.
    skins_sent: BTreeMap<String, (u64, ArmModel)>,
    /// v1.12 Track 1: the player list this client last got (its key).
    player_list_sent: Option<u64>,
    /// v1.14 Track 7: its round trips, measured once it has joined, and
    /// whether it has the others'.
    pub(super) round_trip: Option<voxelcraft::lan::latency::RoundTrip>,
    pub(super) latencies_sent: bool,
    /// v1.7 Track 5: the border, tick state and `/fillbiome` cells this
    /// client last got (revision and level).
    border_sent: Option<(u32, Dimension, Option<i64>)>,
    tick_sent: Option<u32>,
    biomes_sent: Option<(u32, Dimension)>,
    /// v1.11 Track 3: the status ping this connection is, if it is one.
    status: voxelcraft::lan::status::Exchange,
    /// v1.11 Track 2: the guest's IP address, for IP bans.
    address: Option<std::net::IpAddr>,
    /// v1.11 Track 2: the guest's last action (`ServerPlayer.lastActionTime`),
    /// for a dedicated server's idle timeout.
    last_action: Instant,
    /// v1.11 Track 2: a handshake that waits one poll for the same
    /// player's old connection to be closed (Java's duplicate login).
    retry_hello: Option<Packet>,
    /// v1.13 Track 11: its handshake, until its mods are known; the mods
    /// whose client code runs there; and the messages from them.
    gate: voxelcraft::lan::mods::Gate,
    mods: Arc<std::collections::BTreeSet<String>>,
    inbox: voxelcraft::mods::ops::net::Inbox,
    /// v1.13: when it was last told that it does too much for the mods.
    slowed: Option<Instant>,
}
impl Peer {
    pub(super) fn profile_name(&self) -> Option<&str> {
        self.profile.as_deref()
    }

    /// v1.14 Track 7: sends this guest `packet`, or drops a guest it can't
    /// reach.
    pub(super) fn send(&mut self, packet: Packet) {
        if let Err(e) = self.connection.send(packet) {
            self.connection.close(&e.to_string());
        }
    }

    /// v1.8 Track 7: the view distance this guest asked for (chunks).
    pub(super) fn view(&self) -> i32 {
        self.view
    }

    /// v1.12 Track 1: the server's player list, when it isn't the one
    /// this joined guest last got (LAN tag 53).
    pub(super) fn send_player_list(&mut self, list: &[(String, GameMode)], key: u64) {
        if self.profile.is_none() || self.player_list_sent == Some(key) {
            return;
        }
        self.player_list_sent = Some(key);
        if let Err(e) = self.connection.send(Packet::PlayerList(list.to_vec())) {
            self.connection.close(&e.to_string());
        }
    }

    /// v1.8 Track 7: a change to this guest's locator bar (LAN tag 29).
    pub(super) fn send_waypoint(&mut self, packet: &voxelcraft::waypoints::Packet) {
        if let Err(e) = self.connection.send(Packet::Waypoint(packet.clone())) {
            self.connection.close(&e.to_string());
        }
    }

    /// v1.8 Track 7: a dialog for this guest, or `None` to clear its
    /// dialog (LAN tag 31).
    pub(super) fn send_dialog(&mut self, shown: Option<Value>) {
        let packet = Packet::Dialog(shown.map(|v| v.to_string()));
        if let Err(e) = self.connection.send(packet) {
            log::warn!("Couldn't show a dialog to {:?}: {e}", self.profile);
        }
    }

    /// v1.11 Track 2: a styled chat line for this player alone.
    pub(super) fn chat_text(&mut self, line: &voxelcraft::text::Text) {
        let _ = self.connection.send(voxelcraft::lan::chat_packet(line));
    }

    /// Even a default-sized server's `/list uuids` can exceed a plain
    /// Chat. Keep the whole reply in a text component where possible.
    fn command_feedback(&mut self, line: &voxelcraft::text::Text) {
        if line.len() <= 1024 {
            return self.chat_text(line);
        }
        let json = voxelcraft::text::encode(line);
        if json.len() <= voxelcraft::lan::MAX_STYLED_CHAT {
            let _ = self.connection.send(Packet::StyledChat(json));
            return;
        }
        // Even the component is too big. Break between players when
        // possible, keeping each part within a plain Chat.
        let mut start = 0;
        while start < line.len() {
            let mut end = line.floor_char_boundary(start + 1024);
            if end < line.len()
                && let Some(i) = line[start..end].rfind(", ")
            {
                end = start + i + 2;
            }
            self.chat_text(&line.slice(start, end));
            start = end;
        }
    }

    /// v1.11 Track 2: how long since this guest last acted.
    pub(super) fn idle(&self) -> Duration {
        self.last_action.elapsed()
    }

    #[cfg(test)]
    pub(super) fn acted_ago(&mut self, ago: Duration) {
        self.last_action = Instant::now().checked_sub(ago).unwrap_or(self.last_action);
    }

    /// v1.10 Track 1: a chat line for this player alone.
    pub(super) fn chat(&mut self, line: &str) {
        let _ = self.connection.send(Packet::Chat(line.into()));
    }

    /// Adds to what the next snapshot shows this player alone. A guest
    /// reads 64 of these. v1.13 Track 13: a title, subtitle, action bar,
    /// clear, reset or times takes the place of the one before it, which
    /// nobody would have seen, so the last of each always fits.
    pub(super) fn show(&mut self, what: Value) {
        const TITLES: [&str; 6] = ["clear", "reset", "title", "subtitle", "actionbar", "times"];
        if what[0].as_str().is_some_and(|kind| TITLES.contains(&kind)) {
            self.shown.retain(|s| s[0] != what[0]);
            self.shown.push(what);
        } else if self.shown.len() < 64 - TITLES.len() {
            self.shown.push(what);
        }
    }

    /// A command turned this player: held until their own input agrees, as
    /// a respawn's angle is.
    pub(super) fn turn(&mut self, yaw: f32, pitch: f32) {
        self.look_override = Some((yaw, pitch, Instant::now()));
        self.show(json!(["look", yaw, pitch]));
    }

    fn apply_aim(&mut self, agent: &mut Agent, input: Input) {
        let player = &mut agent.session.player;
        // Keep the respawn angle until the client has seen it, including
        // when a pick arrives before the first tick after an instant respawn.
        let respawns = agent.session.respawns;
        if self.respawns.is_some_and(|seen| seen != respawns) {
            self.look_override = Some((player.yaw, player.pitch, Instant::now()));
        }
        self.respawns = Some(respawns);
        (player.yaw, player.pitch) = peer_look(&mut self.look_override, &input);
        agent.selected = usize::from(input.selected);
    }

    fn can_edit_book(&self, agent: &Agent, offhand: bool) -> bool {
        let slot = if offhand { voxelcraft::session::books::OFFHAND_SLOT } else { agent.selected };
        self.inventory.held_matches(slot, &agent.session.inventory)
    }

    /// The inputs live with the player. A connection only owns the
    /// presentation and permission to edit the sign in this level.
    fn forget_menu(&mut self) {
        self.open = false;
        self.body.container = Container::Inventory;
        self.sign_edit = None;
        self.jigsaw_edit = None;
        if let Some((data, _)) = &mut self.command_edit {
            *data = Value::Null;
        }
        self.structure_edit = None;
        self.lectern = Default::default();
        self.book_open.0 = None;
    }

    fn new(connection: Connection) -> Self {
        let address = connection.peer_ip();
        Self {
            address,
            last_action: Instant::now(),
            retry_hello: None,
            gate: Default::default(),
            mods: Default::default(),
            inbox: Default::default(),
            slowed: None,
            connection,
            profile: None,
            connected: Instant::now(),
            input: Input::default(),
            previous_buttons: 0,
            edges: Vec::new(),
            applied: 0,
            last_input: Instant::now(),
            body: Body::default(),
            open: false,
            dimension: Dimension::Overworld,
            dead: false,
            sent: BTreeMap::new(),
            view: 2,
            looked: Default::default(),
            look_override: None,
            respawns: None,
            wood_sent: None,
            sign_edit: None,
            sign_serial: 0,
            menu_serial: 0,
            menu_shown: 0,
            book_open: (None, 0),
            lectern: Default::default(),
            jigsaw_edit: None,
            command_edit: None,
            structure_edit: None,
            structure_serial: 0,
            recipe_book_sent: None,
            advancements_sent: None,
            scoreboard_sent: None,
            scoreboard_parts: scoreboard_parts::Sender::default(),
            pack_parts: pack_parts::Sender::default(),
            statistics_wanted: false,
            inventory: inventory::Sender::default(),
            maps: maps::Sent::default(),
            overlay: None,
            elder_curse: None,
            shown: Vec::new(),
            pots_sent: None,
            fires_sent: None,
            cages_sent: None,
            skins_sent: BTreeMap::new(),
            player_list_sent: None,
            round_trip: None,
            latencies_sent: false,
            border_sent: None,
            tick_sent: None,
            biomes_sent: None,
            status: Default::default(),
        }
    }
}
/// v1.0 R17c: the `client_info` command a guest sends: its model parts'
/// mask and main arm.
fn client_info((parts, left): (ModelParts, bool)) -> String {
    format!("client_info {} {}", parts.0, if left { "left" } else { "right" })
}

/// Reads [`client_info`]'s command.
fn parse_client_info(command: &str) -> Option<(ModelParts, bool)> {
    let mut words = command.strip_prefix("client_info ")?.split_whitespace();
    let parts = words.next()?.parse::<u8>().ok()? & ModelParts::ALL.0;
    let left = match words.next()? {
        "left" => true,
        "right" => false,
        _ => return None,
    };
    words.next().is_none().then_some((ModelParts(parts), left))
}

#[derive(Default)]
pub(super) struct Lan {
    /// v1.13: what guests have had the game keep until it closes
    /// ([`voxelcraft::interned`]). Leaving and joining again doesn't clear it.
    keeping: interned::Guests,
    /// Host ticks with peers, to refresh mob looks once a second.
    look_ticks: u32,
    /// v1.0 R17c: the Skin Customization parts and Main Hand a guest last
    /// sent its host.
    sent_look: Option<(ModelParts, bool)>,
    /// v1.5 Track 6 (DEF-04): the skin a guest last sent its host.
    sent_skin: Option<(u64, ArmModel)>,
    /// v1.5 Track 6 (DEF-04): other players' skins by name: on a host, each
    /// guest's own; on a guest, every other player's, from the host. A
    /// player not here wears the default skin.
    pub skins: BTreeMap<String, PlayerSkin>,
    /// Particle effects since the last state, for clients to replay (JSON requests).
    pub effects: Vec<(DVec3, Value)>,
    /// v1.4 Track 1: the statistics the host sent this guest, until its
    /// Statistics screen takes them.
    pub statistics: Option<voxelcraft::session::stats::Stats>,
    /// Raid horns for other players since the last state, each positioned
    /// for its player: Java's `Raid.playSound` sends every player its own
    /// (issue #98).
    pub horns: Vec<(voxelcraft::entity::PlayerId, DVec3)>,
    /// A client's view of every player's block breaking, from the host.
    pub remote_cracks: Vec<(IVec3, f32)>,
    /// Host tick timing and traffic since the last `LAN stats` log line.
    pub stats_tick_secs: f64,
    pub stats_tick_max: f64,
    stats_ticks: u32,
    stats_sent: u64,
    pub host: Option<Listener>,
    pub(super) peers: Vec<Peer>,
    /// v1.11 Track 2: players to disconnect, and the reason each one's
    /// screen shows (`/kick`, bans, the whitelist, the idle timeout, a
    /// duplicate login), once every guest is back among the peers.
    pub(super) kicks: Vec<(String, String)>,
    /// v1.11 Track 2: chat lines for one online player each (operators'
    /// `[Server: …]` notices), sent with the kicks.
    pub(super) notices: Vec<(String, voxelcraft::text::Text)>,
    /// v1.11 Track 2: each online guest's IP address, for `/ban-ip`.
    pub(super) addresses: BTreeMap<String, std::net::IpAddr>,
    /// v1.11 Track 2: guests whose `/save-all` waits for every level to be
    /// back in place.
    pub(super) pending_saves: Vec<String>,
    pub client: Option<Connection>,
    pub lost: Option<String>,
    /// v1.11 Track 2: this guest's host welcomed it (it joined), so a
    /// disconnect is a lost connection rather than a refused one.
    pub welcomed: bool,
    pub profile: String,
    pub offline_render_distance: Option<i32>,
    /// v1.11 Track 3: what the status ping reports while the world is open
    /// (set by `open_lan`).
    pub status: voxelcraft::lan::status::Info,
    pub mode: GameMode,
    /// Command Access (Java 26.3's `guestCommandAccess`): guests'
    /// commands, while the world allows commands. Off each time the world
    /// opens, as Java's is.
    pub cheats: bool,
    pub pvp: bool,
    /// v1.0 R17d: the world's default game mode changed while guests'
    /// packets were being handled; players are put into it afterwards.
    pub enforce_mode: bool,
    /// The entity id this guest's host gave it.
    pub(super) id: u32,
    sequence: u32,
    /// Inputs the host hasn't acknowledged, each with what the use button
    /// was doing when sampled (a replay must not re-predict item use from a
    /// draw that has since ended).
    predictions: VecDeque<(Input, LanUse)>,
    /// The slot whose bow, crossbow or trident the client predicts is
    /// being drawn. The host keeps it until release or a slot change.
    predicted_draw: Option<usize>,
    /// The selected slot and the hand taking the current bite.
    predicted_eating: Option<(usize, Hand)>,
    /// Other active uses without a client clock, as (slot, slows movement).
    /// A spyglass or a spear occupies a hand even at full movement speed.
    predicted_hold: Option<(usize, bool)>,
    /// Mirrors `Body::main_used` for this press, even if the item was spent.
    predicted_main_used: bool,
    /// v1.0 gap track 6: a bundle in use predicted for the selected slot,
    /// and the use ticks it has run (`BundleItem.getUseDuration` ends it).
    predicted_bundle: Option<(usize, u32)>,
    /// v1.0 final Track F4: a blown goat horn predicted held up (its slot
    /// and use ticks), and the ticks left of the horn cooldown as this
    /// client predicts it (`InstrumentItem.use`).
    predicted_horn: Option<(usize, u32)>,
    horn_cooldown: u32,
    /// Whether the use button was held on the last client tick.
    use_was_held: bool,
    /// Use was pressed since the last client tick (it may also have been
    /// released and pressed again in between).
    use_pressed: bool,
    /// The input sequence of the latest use press or release: a snapshot
    /// acknowledging it settles predicted item use.
    use_edge_sequence: u32,
    ready: bool,
    messages: VecDeque<voxelcraft::text::Text>,
    /// The host's respawn count for this client's player, from the last snapshot.
    respawns: Option<u64>,
    /// The active sign editor request this client opened. A later
    /// snapshot revokes it if the sign, editor or permission changed.
    pub(super) sign_serial: Option<u32>,
    /// v1.13 Track 4: the last mod menu this client opened.
    menu_serial: u32,
    /// The last held book request this client opened.
    book_serial: u32,
    pub(super) lectern: Option<super::books::RemotePage>,
    /// v1.5 Track 4: the last command block edit request this client opened.
    command_serial: u32,
    /// v1.6 Track 6: a guest's own operator status, from the host's
    /// snapshots (Java's `ClientboundEntityEventPacket` permission events),
    /// for the Operator Utilities tab.
    pub operator: bool,
    inventory: inventory::Receiver,
    inventory_revision: u32,
    /// v1.6 Track 5: the parts of a large scoreboard so far.
    scoreboard_parts: scoreboard_parts::Receiver,
    /// v1.7 Track 1: the host's data pack recipes and advancements so far.
    pack_parts: pack_parts::Receiver,
    /// v1.0 final F6: a guest's raid bar, from the host's last snapshot
    /// (Java's `ServerBossEvent` sends it to every player in the raid).
    pub raid_bar: Option<voxelcraft::entity::raid::Bar>,
    /// v1.5 Track 3: the custom boss bars the host shows this guest.
    pub boss_bars: Vec<voxelcraft::bossbar::Shown>,
    /// v1.4 Track 3: this guest has its first advancement progress, which
    /// comes without toasts.
    pub advancements_synced: bool,
}
impl Lan {
    /// v1.14 Track 4: an overlay message for one guest's next snapshot.
    pub(super) fn show_overlay(&mut self, name: &str, text: &str) {
        if let Some(peer) = self.peers.iter_mut().find(|p| p.profile.as_deref() == Some(name)) {
            peer.overlay = Some(text.to_owned());
        }
    }

    /// [`Peer::show`] for the guest `name`, if it is one.
    pub(super) fn show_to(&mut self, name: &str, what: Value) {
        if let Some(peer) = self.peers.iter_mut().find(|p| p.profile.as_deref() == Some(name)) {
            peer.show(what);
        }
    }

    /// The overlay message waiting for a guest, taken.
    #[cfg(test)]
    pub(super) fn take_overlay(&mut self, name: &str) -> Option<String> {
        self.peers.iter_mut().find(|p| p.profile.as_deref() == Some(name))?.overlay.take()
    }

    pub(super) fn forget_menu(&mut self, name: &str) {
        if let Some(peer) = self.peers.iter_mut().find(|p| p.profile.as_deref() == Some(name)) {
            peer.forget_menu();
        }
    }

    /// The guest has a displayed use, not the host's running hand state.
    /// Keep these uses until release, a slot change or a host correction.
    /// The other draws, bundles and horns have their own prediction below.
    fn other_hold(slot: usize, off: bool, animation: UseAnimation) -> Option<(usize, bool)> {
        use UseAnimation::*;
        let slower = match animation {
            Block | Brush => true,
            Spyglass | Spear => false,
            Bow | Crossbow | TootHorn if off => true,
            _ => return Option::None,
        };
        Some((slot, slower))
    }

    /// Resolve a new bite against this input's view, or check the hand
    /// already eating. This part of use prediction runs during replay too.
    fn sample_eating(
        &mut self,
        session: &voxelcraft::session::PlayerSession,
        world: &World,
        input: &Input,
        pressed: bool,
        other_use: bool,
    ) -> bool {
        let held = input.buttons & 16 != 0;
        if pressed || !held {
            self.predicted_main_used = false;
        }
        let slot = usize::from(input.selected).min(8);
        self.predicted_hold = self.predicted_hold.filter(|&(s, _)| held && !pressed && s == slot);
        // An active draw lasts even when it could no longer start (a
        // Riptide trident leaving rain). Replay supplies the sampled timers.
        if !held || other_use || self.predicted_hold.is_some() {
            self.predicted_eating = None;
            return false;
        }
        let sneaking = input.buttons & 2 != 0;
        let continuing = self.predicted_eating.filter(|&(s, _)| !pressed && s == slot).map(|(_, hand)| hand);
        self.predicted_eating = match session.predict_use(slot, world, sneaking, continuing) {
            PredictedUse::Hold { hand, animation } if pressed => {
                let off = hand == Hand::Off;
                if !matches!(animation, UseAnimation::Bow | UseAnimation::Crossbow)
                    || off && session.can_draw(voxelcraft::inventory::OFFHAND, world)
                {
                    self.predicted_hold = Self::other_hold(slot, off, animation);
                }
                None
            }
            PredictedUse::Swing(Hand::Main) => {
                self.predicted_main_used = true;
                None
            }
            PredictedUse::Eat { hand: Hand::Off, .. } if self.predicted_main_used && continuing.is_none() => None,
            PredictedUse::Eat { hand, drink } => {
                let composting = !drink
                    && !sneaking
                    && session
                        .block_target_with(world, slot)
                        .and_then(|(pos, _)| world.get_block(pos))
                        .and_then(voxelcraft::world::composter::level)
                        .is_some();
                (!composting).then_some((slot, hand))
            }
            _ => None,
        };
        self.predicted_eating.is_some()
    }

    /// Advance item use once per client tick. Replaying a sampled input
    /// must not run the bundle, horn or cooldown clocks a second time.
    fn sample_use(
        &mut self,
        session: &voxelcraft::session::PlayerSession,
        world: &World,
        input: &Input,
        pressed: bool,
    ) -> LanUse {
        let slot = usize::from(input.selected).min(8);
        // Only a new press chooses a hand. A main-hand cooldown ending
        // doesn't interrupt the off-hand bundle already being emptied.
        use voxelcraft::content::bundle::is_bundle;
        let main = session.inventory.get(slot);
        let sneaking = input.buttons & 2 != 0;
        let holds_bundle = if pressed {
            session.bundle_hand(slot, world).is_some_and(|(hand, _)| {
                hand == Hand::Main || session.use_swing_hand(slot, world, sneaking) == Some(Hand::Off)
            })
        } else {
            [main, session.inventory.offhand].into_iter().flatten().any(|s| is_bundle(s.item))
        };
        self.predicted_bundle = match self.predicted_bundle {
            _ if input.buttons & 16 == 0 || !holds_bundle => None,
            Some((s, ticks)) if !pressed && s == slot => {
                (ticks + 1 < voxelcraft::session::bundles::USE_TICKS).then_some((slot, ticks + 1))
            }
            _ if pressed && !session.block_takes_use(slot, world, sneaking) => Some((slot, 0)),
            _ => None,
        };
        let bundle = self.predicted_bundle.is_some();
        // v1.0 final Track F4: `InstrumentItem.use` holds the horn up for
        // its 140-tick use, and the press starts the item's cooldown.
        use voxelcraft::content::goat_horn;
        self.horn_cooldown = self.horn_cooldown.saturating_sub(1);
        let holds_horn = main.is_some_and(|s| goat_horn::instrument(s.item).is_some());
        self.predicted_horn = match self.predicted_horn {
            _ if input.buttons & 16 == 0 || !holds_horn => None,
            Some((s, ticks)) if !pressed && s == slot => {
                (ticks + 1 < goat_horn::USE_TICKS).then_some((slot, ticks + 1))
            }
            _ if pressed
                && self.horn_cooldown == 0
                && !session.item_cooling_down(slot)
                && !session.block_takes_use(slot, world, sneaking) =>
            {
                self.horn_cooldown = goat_horn::USE_TICKS;
                Some((slot, 0))
            }
            _ => None,
        };
        let horn = self.predicted_horn.is_some();
        let drawing = self.predicted_draw == Some(slot);
        let eating = self.sample_eating(session, world, input, pressed, drawing || bundle || horn);
        let other_slow = self.predicted_hold == Some((slot, true));
        LanUse { eating, drawing, other_slow, bundle, horn }
    }

    /// The world's remembered session rules, `cheats,pvp` as `0` or `1`.
    pub(super) fn rules_text(&self) -> String {
        format!("{},{}", u8::from(self.cheats), u8::from(self.pvp))
    }

    /// Restores [`Lan::rules_text`]'s PvP as the next session's default;
    /// command line flags can still switch it on. Malformed text keeps it
    /// off. v1.0 R17d: Command Access isn't restored: Java's
    /// `IntegratedServer.guestCommandAccess` starts off each time the world
    /// opens (the save still records it, for older versions).
    pub(super) fn restore_rules(&mut self, text: Option<&str>) {
        let mut parts = text.unwrap_or("").split(',').map(|v| v == "1");
        let _cheats = parts.next();
        self.pvp |= parts.next().unwrap_or(false);
    }

    pub(super) fn has_peers(&self) -> bool {
        !self.peers.is_empty()
    }
    /// Each LAN player's profile with what it is breaking.
    pub(super) fn bodies(&self) -> impl Iterator<Item = (&str, Option<(IVec3, f32)>)> {
        self.peers.iter().filter_map(|p| Some((p.profile.as_deref()?, p.body.breaking())))
    }
}

impl Game {
    /// Every player's block breaking: the host's, controller and LAN players' (their bodies)
    /// and CLI agents'. On a LAN client, the host's list.
    pub(super) fn all_breaking(&self) -> Vec<(IVec3, f32)> {
        if self.lan.client.is_some() {
            return self.lan.remote_cracks.clone();
        }
        // v1.10 Track 1: the host's own only in the host's level.
        let mut out: Vec<_> = self.body.actions.breaking.into_iter().filter(|_| self.host_present()).collect();
        for (name, bot) in self.agents.players.iter().filter(|(_, b)| b.active) {
            let body = self
                .pad_view(name)
                .map(|p| p.breaking)
                .or_else(|| self.lan.bodies().find(|b| b.0 == name).map(|b| b.1));
            out.extend(body.unwrap_or_else(|| bot.agent.breaking(&self.world)));
        }
        // v1.0 gap Track 2: doors mobs are breaking (`destroyBlockProgress`).
        out.extend(self.mobs.entities.door_cracks());
        out.retain(|&(_, f)| f > 0.0);
        out
    }
    /// Crack decals within 32 blocks of `eye`, nearest first.
    pub(super) fn cracks_seen_from(&self, eye: DVec3) -> Vec<(IVec3, u16)> {
        let mut cracks: Vec<_> = self
            .all_breaking()
            .into_iter()
            .filter(|(p, _)| (p.as_dvec3() + 0.5).distance_squared(eye) < 32.0 * 32.0)
            .collect();
        cracks.sort_by(|a, b| {
            (a.0.as_dvec3() + 0.5).distance_squared(eye).total_cmp(&(b.0.as_dvec3() + 0.5).distance_squared(eye))
        });
        cracks.dedup_by_key(|c| c.0);
        cracks
            .into_iter()
            .take(crate::render::MAX_CRACKS)
            .map(|(p, f)| (p, crate::world::block::tex::CRACK_0 + (f * 10.0).min(9.0) as u16))
            .collect()
    }
}

/// Whether a guest's packet can bring item names and components the game
/// hasn't met, each of which it keeps until it closes. A command's line can
/// as soon as it is read, also one that is refused then.
fn names_data(packet: &Packet) -> bool {
    match packet {
        Packet::Book { .. }
        | Packet::Jigsaw(_)
        | Packet::CommandBlock(_)
        | Packet::StructureBlock(_)
        | Packet::CommandSuggestion { .. }
        | Packet::CustomClick { .. } => true,
        Packet::Command(c) => {
            let typed = c.starts_with('/') || c.starts_with("book ") || c.starts_with("commandblock ");
            typed || super::anvil::parse_rename(c).is_some()
        }
        _ => false,
    }
}

impl Drop for Lan {
    fn drop(&mut self) {
        for peer in &mut self.peers {
            peer.connection.close("Server closed");
        }
        if let Some(client) = &mut self.client {
            client.close("Player left");
        }
    }
}
/// One place in the LAN advertisement belongs to the desktop host.
const LAN_GUESTS: usize = voxelcraft::lan::MAX_PLAYERS - 1;
const LAN_FULL: &str = "LAN server is full (8 clients)";
/// v1.11 Track 3: connections beyond the eight guests, for status pings.
const STATUS_ROOM: usize = 4;

fn lan_profile_path(saves: &Path) -> PathBuf {
    saves.parent().unwrap_or(saves).join("lan-profile.txt")
}

/// Saves `name` as the Local Profile shared by every world in `saves`, logging a failure.
pub(super) fn save_lan_profile(saves: &Path, name: &str) {
    let path = lan_profile_path(saves);
    if let Some(dir) = path.parent()
        && let Err(e) = std::fs::create_dir_all(dir)
    {
        log::warn!("could not create {} for the LAN profile: {e}", dir.display());
        return;
    }
    if let Err(e) = std::fs::write(&path, name) {
        log::warn!("could not save the LAN profile to {}: {e}", path.display());
    }
}

pub(super) fn local_profile(saves: &Path) -> String {
    let path = lan_profile_path(saves);
    if let Ok(name) = std::fs::read_to_string(&path)
        && voxelcraft::control::valid_name(name.trim())
    {
        return name.trim().into();
    }
    let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let name = format!("Player_{:08x}", nonce as u32);
    save_lan_profile(saves, &name);
    name
}
fn vector(v: &Value) -> Option<DVec3> {
    let a = v.as_array()?;
    if a.len() != 3 {
        return None;
    }
    let p = DVec3::new(a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?);
    (p.is_finite() && p.abs().max_element() <= 30_000_000.0).then_some(p)
}
/// Most bytes of sign, shelf and bookshelf contents in one snapshot, a
/// quarter of the frame; the nearest entries go first.
const WOOD_BYTES: usize = voxelcraft::lan::MAX_FRAME / 4;
const STATE_BYTES: usize = voxelcraft::lan::MAX_FRAME - 17;

/// Keep a slot for every item before spending the rest of the frame on
/// details. The server still handles clicks against the complete chest.
/// `chests` are the open ones by the field of `container` each goes in.
fn fit_chests(mut v: Value, chests: &[(&str, &Chest)]) -> (Option<Value>, bool) {
    let plain = |chest: &Chest| Chest { slots: chest.slots.map(|slot| slot.map(|s| Stack::new(s.item, s.count))) };
    let mut views: Vec<Chest> = chests.iter().map(|(_, chest)| plain(chest)).collect();
    let show = |v: &mut Value, views: &[Chest]| {
        for ((key, _), view) in chests.iter().zip(views) {
            v["container"][*key] = Value::String(view.serialize());
        }
    };
    show(&mut v, &views);
    let (Some(mut v), shed) = fit_state(v) else { return (None, true) };
    if !v["container"].is_object() {
        return (Some(v), shed);
    }
    let mut remaining = STATE_BYTES - serde_json::to_vec(&v).unwrap().len();
    let shown = views.iter_mut().flat_map(|view| view.slots.iter_mut());
    for (shown, slot) in shown.zip(chests.iter().flat_map(|(_, chest)| chest.slots)) {
        let Some(mut stack) = slot else { continue };
        // Check interned field sizes before copying potentially many MiB.
        if stack.extra.is_some_and(|e| e.field().len() > remaining) {
            stack.extra = None;
        }
        if stack.payload.is_some_and(|p| p.field().len() > remaining) {
            stack.payload = None;
        }
        // Stack strings need no JSON escaping. Include all delimiters and
        // optional fields in the cost of replacing this slot.
        let cost = stack_to_string(Some(stack)).len() - stack_to_string(*shown).len();
        if cost <= remaining {
            *shown = Some(stack);
            remaining -= cost;
        }
    }
    show(&mut v, &views);
    (Some(v), shed)
}

/// Whether the stacks in `chest` have so much to say that the snapshot may
/// not fit a frame.
fn long_chest(chest: &Chest) -> bool {
    chest.slots.iter().flatten().map(long_fields).sum::<usize>() > STATE_BYTES / 4
}

/// The bytes of a stack's two fields without a small bound of their own.
fn long_fields(stack: &Stack) -> usize {
    stack.extra.map_or(0, |e| e.field().len()) + stack.payload.map_or(0, |p| p.field().len())
}

/// v1.14: `stack`, its text at most about `most` bytes long: without what
/// isn't seen on it, then its names, its contents and all its components.
fn shortened(mut stack: Stack, most: usize) -> Stack {
    use voxelcraft::inventory::extra::{Extra, with_extra};
    let fits = |s: Stack| long_fields(&s) <= most && stack_to_string(Some(s)).len() <= most;
    if fits(stack) {
        return stack;
    }
    stack = with_extra(stack, Extra::keep_looks);
    if !fits(stack) {
        (stack.name, stack.item_name, stack.hive) = (Default::default(), None, None);
    }
    if !fits(stack) {
        stack.payload = None;
    }
    if !fits(stack) {
        stack = with_extra(stack, |e| *e = Extra { missing: e.missing.take(), ..Default::default() });
    }
    stack
}

/// The stacks a snapshot of others and of the open screen has as lists or
/// one by one, each [`shortened`].
fn shorten_stacks(v: &mut Value) {
    let shorten = |text: &mut Value| {
        if let Some(stack) = text.as_str().filter(|t| t.len() > APPEARANCE_BYTES).and_then(stack_from_str).flatten() {
            *text = Value::String(stack_to_string(Some(shortened(stack, APPEARANCE_BYTES))));
        }
    };
    let mut container = v.get_mut("container");
    for key in ["work", "slots"] {
        let list = container.as_mut().and_then(|c| c.get_mut(key)).and_then(Value::as_array_mut);
        list.into_iter().flatten().for_each(shorten);
    }
}

/// Shed optional fields until a snapshot fits one frame. Also report
/// whether the next snapshot needs to repeat mob looks.
fn fit_state(mut v: Value) -> (Option<Value>, bool) {
    let mut encoded = Vec::new();
    let mut size = |v: &Value| {
        encoded.clear();
        serde_json::to_writer(&mut encoded, v).map_or(usize::MAX, |()| encoded.len())
    };
    let mut bytes = size(&v);
    // Display rows arrive nearest first. Drop only the tail that doesn't
    // fit, counting each escaped row and its comma once. Removing the
    // whole field also saves its key and clears old copies on the guest.
    if bytes > STATE_BYTES
        && let Some(extras) = v.get_mut("extras").and_then(Value::as_object_mut)
        && let Some(rows) = extras.get_mut("displays").and_then(Value::as_array_mut)
    {
        while bytes > STATE_BYTES && bytes != usize::MAX && rows.len() > 1 {
            bytes -= size(&rows.pop().unwrap()) + 1;
        }
        if bytes > STATE_BYTES {
            extras.remove("displays");
            bytes = size(&v);
        }
    }
    let mut shed_looks = false;
    for shed in [
        "kept",
        "statistics",
        // v1.5: re-sent until one arrives (the scoreboard by revision, the
        // edit screen by serial; boss bars every snapshot).
        "scoreboard",
        "command_edit",
        "structure_boxes",
        "structure_edit",
        "boss_bars",
        "recipe_book",
        "advancements",
        "extras",
        "workstations",
        "copper_golem_statues",
        "pot_wobbles",
        "pots",
        "campfires",
        "cages",
        "biome_edits",
        "wood",
        "decor",
        "items",
        "looks",
        "mobs",
        // v1.14: what a stack has to say about itself, then the screen it
        // lies in: a guest that hears nothing at all is disconnected.
        "stacks",
        "container",
    ] {
        if bytes <= STATE_BYTES {
            return (Some(v), shed_looks);
        }
        match shed {
            "looks" => {
                shed_looks = true;
                if let Some(mobs) = v["mobs"].as_array_mut() {
                    for m in mobs {
                        if let Some(m) = m.as_object_mut() {
                            m.remove("look");
                        }
                    }
                }
            }
            "stacks" => shorten_stacks(&mut v),
            // An empty boss bar list is what clears the guest's bars, and
            // is already smaller than `null`.
            "boss_bars" if v["boss_bars"].as_array().is_some_and(Vec::is_empty) => {}
            key => v[key] = Value::Null,
        }
        bytes = size(&v);
    }
    ((bytes <= STATE_BYTES).then_some(v), true)
}

/// A LAN peer's look: its input, unless a respawn angle is still held
/// because the client hasn't reported adopting it (see `Peer::look_override`).
fn peer_look(look_override: &mut Option<(f32, f32, Instant)>, input: &Input) -> (f32, f32) {
    if let Some((yaw, pitch, since)) = *look_override {
        let turn = (input.yaw - yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        if (turn.abs() < 0.01 && (input.pitch - pitch).abs() < 0.01) || since.elapsed() > Duration::from_secs(2) {
            *look_override = None;
        } else {
            return (yaw, pitch);
        }
    }
    (input.yaw.rem_euclid(std::f32::consts::TAU), input.pitch.clamp(-1.55, 1.55))
}

fn state(agent: &Agent, name: &str) -> Value {
    // A charged trident slows movement even if rain stops. Spear charges
    // keep full speed (PlayerSession::using_item).
    let drawing = agent
        .session
        .drawing_slot()
        .or_else(|| (agent.session.charging_weapon() && !agent.session.charging_spear()).then_some(agent.selected));
    json!({"id":agent.session.id.0,"name":name,"pos":agent.session.player.pos.to_array(),"vel":agent.session.player.vel.to_array(),
        "yaw":agent.session.player.yaw,"pitch":agent.session.player.pitch,"ground":agent.session.player.on_ground,"flying":agent.session.player.flying,
        "sprint":agent.session.player.sprinting,"motion":agent.session.player.carried_motion(),"stuck":agent.session.player.carried_stuck().to_array(),"mode":agent.session.mode.name(),"selected":agent.selected,
        "time_since_rest":agent.session.vitals.time_since_rest,"ticks_frozen":agent.session.vitals.ticks_frozen,"health":agent.session.vitals.health,"air":agent.session.vitals.air,
        "food":agent.session.vitals.hunger.food,"saturation":agent.session.vitals.hunger.saturation,"exhaustion":agent.session.vitals.hunger.exhaustion,
        "death":agent.session.vitals.death,"xp":agent.session.vitals.xp.serialize(),"effects":agent.session.vitals.effects.serialize(),"sleep":agent.session.sleeping,"vehicle":agent.session.player.vehicle,
        "respawns":agent.session.respawns,"drawing":drawing,"consuming":agent.session.consuming(),
        // v1.14 Track 7: what the guest's own hands hold up, and how many
        // totems have saved them (one more spins up over their view).
        "use":agent.session.using(agent.selected).map(Using::to_json),"totems":agent.session.vitals.totems_used,
        // v1.14: the stack that did, while its burst lasts, unless it is a
        // plain totem.
        "totem":agent.session.saved_by()
            .filter(|s| agent.session.vitals.totem_burst > 0 && *s != Stack::new(crate::item::Item::TOTEM_OF_UNDYING, 1))
            .map(|s| stack_appearance(Some(s))),
        "glide":agent.session.player.fall_flying,"glide_ticks":agent.session.player.fall_fly_ticks,
        // v1.0 round 2 R1: the bed a sleeper lies in and Riptide's spin, for their poses.
        "bed":bed_json(&agent.session.player),"spin":agent.session.player.spin_attack,
        // R18: arrows and stingers stuck in the player.
        "in_body":[agent.session.player.stuck.arrows, agent.session.player.stuck.stingers],
        "fire":agent.session.vitals.burning(),
        // R11f: the parrots on the shoulders, by variant.
        "shoulders":agent.session.shoulders.view(),
        // v1.8 Track 6: `/attribute`'s changes, which the guest's own
        // movement reads (speed, jump, step height, gravity, scale).
        "attributes":(!agent.session.vitals.attributes.unsaved()).then(|| agent.session.vitals.attributes.to_json()),
        // v1.14 Track 6: what waits on a stack's own `use_cooldown`.
        "cooldowns":(!agent.session.vitals.cooldowns.is_empty()).then(|| agent.session.vitals.cooldowns.to_json()),
        // v1.14 Track 9: what a spectator sees through.
        "camera":super::spectator::camera_json(&agent.session)})
}
/// What clients need of *other* players: pose, held item, armor and health, not their inventory.
/// Rounds to a millimetre (or a thousandth of a radian): plenty for drawing, far fewer bytes.
fn r3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}
/// v1.14: the most of a stack's text the others are sent, for each hand and
/// each piece of armor every tick. A stack may carry 32 KiB for each of its
/// own components.
const APPEARANCE_BYTES: usize = 2 * 1024;
fn stack_appearance(stack: Option<Stack>) -> String {
    // Book and storage contents are invisible in other players' hands.
    stack_to_string(stack.map(|mut stack| {
        if stack.payload.is_some_and(|p| {
            matches!(
                p.get(),
                Payload::WritableBook(_) | Payload::WrittenBook(_) | Payload::Container(_) | Payload::Bundle(_)
            )
        }) {
            stack.payload = None;
        }
        shortened(stack, APPEARANCE_BYTES)
    }))
}
fn state_lite(agent: &Agent, name: &str, swing: Option<f32>, off_swing: Option<f32>, using: Option<Using>) -> Value {
    player_row(&agent.session, agent.selected, name, swing, off_swing, using)
}
/// [`state_lite`] of any player, the host included, holding slot `selected`.
fn player_row(
    s: &voxelcraft::session::PlayerSession,
    selected: usize,
    name: &str,
    swing: Option<f32>,
    off_swing: Option<f32>,
    using: Option<Using>,
) -> Value {
    let p = s.player.pos;
    json!({"swing":swing.map(|t| r3(t as f64)),"off_swing":off_swing.map(|t| r3(t as f64)),"use":using.map(Using::to_json),"id":s.id.0,"name":name,"pos":[r3(p.x), r3(p.y), r3(p.z)],"vel":[0.0, 0.0, 0.0],
        "yaw":r3(s.player.yaw as f64),"pitch":r3(s.player.pitch as f64),"ground":s.player.on_ground,
        "flying":s.player.flying,"sneak":s.player.sneaking,"mode":s.mode.name(),"selected":selected,
        // v1.14 Track 8: for the dust of their sprint.
        "sprint":s.player.sprinting,
        // v1.14: `DATA_POSE`, for how they stand, crouch and swim.
        "pose":s.player.pose as u8,
        "held":stack_appearance(s.inventory.get(selected)),
        "armor":s.inventory.armor.iter().copied().map(stack_appearance).collect::<Vec<_>>(),
        "offhand":stack_appearance(s.inventory.offhand),
        "time_since_rest":s.vitals.time_since_rest,"ticks_frozen":s.vitals.ticks_frozen,"health":s.vitals.health,"death":s.vitals.death,"sleep":s.sleeping,"vehicle":s.player.vehicle,
        "glide":s.player.fall_flying,"glide_ticks":s.player.fall_fly_ticks,
        "bed":bed_json(&s.player),"spin":s.player.spin_attack,
        // v1.0 gap Track 8d: on fire, for Java's flame on other players.
        // R18: and what is stuck in them, for `ArrowLayer` and `BeeStingerLayer`.
        "in_body":[s.player.stuck.arrows, s.player.stuck.stingers],
        "fire":s.vitals.burning(),
        // R11f: the parrots on the shoulders, by variant.
        "shoulders":s.shoulders.view(),
        // v1.14 leftovers: how far off their name shows.
        "attributes":s.vitals.attributes.name_distances_json()})
}
/// v1.0 round 2 R1: a sleeper's bed facing (`getBedOrientation`) as its x and z steps.
fn bed_json(player: &crate::player::Player) -> Value {
    player.bed_facing.map_or(Value::Null, |f| json!([f.offset().x, f.offset().z]))
}
/// v1.3 Track 3 (UX-02): decodes an invisible illusioner's `[ticks, prev[4], cur[4]]`
/// from a LAN snapshot.
fn parse_illusion(v: &Value) -> Option<Box<crate::entity::Illusion>> {
    let a = v.as_array()?;
    let ticks = a.first()?.as_u64()?.min(3) as u8;
    let group = |i: usize| -> Option<[DVec3; 4]> {
        let g = a.get(i)?.as_array()?;
        let mut out = [DVec3::ZERO; 4];
        for (slot, item) in out.iter_mut().zip(g.iter()) {
            *slot = vector(item)?;
        }
        (g.len() == 4).then_some(out)
    };
    Some(Box::new(crate::entity::Illusion { ticks, offsets: [group(1)?, group(2)?], shuffled: false }))
}
fn apply(agent: &mut Agent, v: &Value) {
    if let Some(pos) = vector(&v["pos"]) {
        agent.previous_pos = agent.session.player.pos;
        agent.session.player.pos = pos;
    }
    if let Some(vel) = vector(&v["vel"]) {
        agent.session.player.vel = vel;
    }
    if let Some(mode) = v["mode"].as_str().and_then(GameMode::from_name) {
        agent.set_mode(mode);
    }
    agent.session.player.yaw = v["yaw"].as_f64().unwrap_or(0.0) as f32;
    agent.session.player.pitch = v["pitch"].as_f64().unwrap_or(0.0) as f32;
    agent.session.player.on_ground = v["ground"] == true;
    agent.session.player.flying = v["flying"] == true;
    // v0.16 Track B: gliding on elytra.
    agent.session.player.fall_flying = v["glide"] == true;
    agent.session.player.fall_fly_ticks = v["glide_ticks"].as_u64().unwrap_or(0).min(u64::from(u32::MAX)) as u32;
    // Java's latched sprint, so a client's replayed inputs accelerate as the host's did.
    agent.session.player.sprinting = v["sprint"] == true;
    if let Some(m) = v["motion"].as_array().filter(|m| m.len() == 4) {
        let byte = |i: usize| m[i].as_u64().unwrap_or(0).min(255) as u8;
        agent.session.player.restore_carried_motion([byte(0), byte(1), byte(2), byte(3)]);
    }
    if let Some(stuck) = vector(&v["stuck"]) {
        agent.session.player.restore_carried_stuck(stuck);
    }
    agent.selected = v["selected"].as_u64().unwrap_or(0).min(8) as usize;
    if let Some(held) = v["held"].as_str() {
        // Another player's lite state: just what is drawn.
        agent.session.inventory = crate::inventory::Inventory::default();
        agent.session.inventory.slots[agent.selected] = stack_from_str(held).flatten();
        for (slot, s) in agent.session.inventory.armor.iter_mut().zip(v["armor"].as_array().into_iter().flatten()) {
            *slot = s.as_str().and_then(stack_from_str).flatten();
        }
        agent.session.inventory.offhand = v["offhand"].as_str().and_then(stack_from_str).flatten();
    }
    agent.session.player.sneaking = v["sneak"] == true;
    // R11f: the shoulder parrots the host draws (older hosts send none).
    agent.session.shoulders.set_view(&v["shoulders"]);
    agent.session.vitals = crate::simulation::survival::Vitals::restore(
        v["health"].as_f64().unwrap_or(20.0) as f32,
        v["air"].as_f64().unwrap_or(15.0) as f32,
        v["death"].as_str().map(str::to_owned),
    );
    agent.session.vitals.hunger = crate::simulation::survival::Hunger::restore(
        v["food"].as_f64().unwrap_or(20.0) as f32,
        v["saturation"].as_f64().unwrap_or(5.0) as f32,
        v["exhaustion"].as_f64().unwrap_or(0.0) as f32,
    );
    if let Some(xp) = v["xp"].as_str().and_then(crate::simulation::experience::Experience::parse) {
        agent.session.vitals.xp = xp;
    }
    agent.session.vitals.time_since_rest = v["time_since_rest"].as_u64().unwrap_or(0).min(i32::MAX as u64) as u32;
    agent.session.vitals.totems_used = v["totems"].as_u64().unwrap_or(0) as u32;
    agent.session.vitals.ticks_frozen = v["ticks_frozen"].as_u64().unwrap_or(0).min(140) as u16;
    // v1.8 Track 6: the host's `/attribute` changes (none from older hosts;
    // in other players' lite states only what their name tags read).
    agent.session.vitals.attributes.load(crate::entity::attributes::Attributes::from_json(&v["attributes"]));
    agent.session.vitals.cooldowns = crate::simulation::cooldowns::Cooldowns::from_json(&v["cooldowns"]);
    if let Some(effects) = v["effects"].as_str() {
        agent.session.vitals.effects = crate::simulation::effects::Effects::deserialize(effects);
    }
    if v["effects"].is_string() || !agent.session.vitals.attributes.unsaved() {
        agent.session.vitals.restore_boosted_health(v["health"].as_f64().unwrap_or(20.0) as f32);
    }
    agent.session.sync_attributes();
    agent.session.sleeping = v["sleep"].as_f64().map(|f| f as f32);
    // v1.0 round 2 R1: the sleeping and Riptide poses, as the host has them.
    {
        use crate::entity::model::PlayerPose;
        let player = &mut agent.session.player;
        player.sleeping = agent.session.sleeping.is_some();
        player.bed_facing = v["bed"].as_array().filter(|a| a.len() == 2).and_then(|a| {
            let step = |i: usize| a[i].as_i64().and_then(|n| i32::try_from(n).ok());
            crate::world::block::Facing::from_offset(glam::IVec3::new(step(0)?, 0, step(1)?))
        });
        player.spin_attack = v["spin"] == true;
        if player.sleeping {
            player.pose = PlayerPose::Sleeping;
        } else if player.spin_attack {
            player.pose = PlayerPose::SpinAttack;
        } else {
            // v1.14: another player's. Neither pose above outlives its cause.
            if let Some(pose) = v["pose"].as_u64().and_then(|p| PlayerPose::ALL.get(p as usize)) {
                player.pose = *pose;
            }
            if matches!(player.pose, PlayerPose::Sleeping | PlayerPose::SpinAttack) {
                player.pose = PlayerPose::Standing;
            }
        }
    }
    agent.session.player.vehicle = v["vehicle"].as_u64().and_then(|id| u32::try_from(id).ok());
    // R18: the host's counts of what is stuck in the player (Java syncs them
    // as entity data), placed by the player's id.
    if let Some(n) = v["in_body"].as_array().filter(|n| n.len() == 2) {
        let count = |i: usize| n[i].as_i64().unwrap_or(0).clamp(0, 64) as i32;
        let stuck = &mut agent.session.player.stuck;
        (stuck.arrows, stuck.stingers, stuck.seed) = (count(0), count(1), i64::from(agent.session.id.0));
    }
    // v1.0 gap Track 8d: the host's word on whether this player burns (the
    // flame on them, the screen's fire); the next snapshot renews it.
    if v["fire"] == true {
        agent.session.vitals.ignite(1.0);
    }
    // v1.14 Track 7: the item in use, which this copy doesn't use itself.
    agent.session.show_using(Using::from_json(&v["use"]));
}

impl Game {
    pub(super) fn open_lan(&mut self, address: SocketAddr) -> Result<(), String> {
        if self.lan.client.is_some() {
            return Err("Only the host can open a world to LAN".into());
        }
        if self.lan.host.is_some() {
            return Err("World is already open to LAN".into());
        }
        self.lan.host = Some(Listener::bind(address).map_err(|e| format!("Could not host LAN: {e}"))?);
        // v1.11 Track 3: Java's integrated server reports its message of
        // the day and the world's icon (`loadStatusIcon` falls back to the
        // world's `icon.png`), read once as the server starts.
        self.lan.status = voxelcraft::lan::status::Info {
            motd: self.world_name.clone(),
            max_players: voxelcraft::lan::MAX_PLAYERS,
            favicon: self.world_icon.as_ref().and_then(|i| voxelcraft::lan::status::load_favicon(i.path())),
            mods: self.hosted_mods(),
        };
        let port = self.lan.host.as_ref().unwrap().address.port();
        let message = format!("Local game hosted on port {port}");
        eprintln!("{message}");
        self.chat_line(&message);
        self.show_popup(&message);
        Ok(())
    }
    pub(super) fn close_lan(&mut self, reason: &str) {
        let mut lan = std::mem::take(&mut self.lan);
        if let Some(distance) = lan.offline_render_distance {
            self.settings.render_distance = distance;
        }
        for peer in &mut lan.peers {
            peer.connection.close(reason);
            // v1.10 Track 1: back from whichever level it played in.
            if let Some(name) = peer.profile.clone() {
                self.bring_home(&name);
            }
        }
        if let Some(client) = &mut lan.client {
            client.close("Player left");
        }
    }
    pub(super) fn lan_send(&mut self, packet: Packet) {
        if let Some(c) = &mut self.lan.client
            && let Err(e) = c.send(packet).and_then(|()| c.flush())
        {
            self.lan.lost = Some(format!("Connection lost: {e}"));
        }
    }
    /// v1.8 Track 7: a dialog button's custom action, to the host (LAN
    /// tag 32).
    pub(super) fn lan_custom_action(&mut self, id: &str, payload: Option<&Value>) {
        self.lan_send(Packet::CustomClick { id: id.to_string(), payload: payload.map(Value::to_string) });
    }

    pub(super) fn lan_command(&mut self, command: &str) {
        self.lan_send(Packet::Command(command.into()));
    }
    /// A click on the host's copy of this guest's screen; `selected` is the
    /// clicked bundle's selected stack.
    pub(super) fn lan_click(&mut self, slot: u16, right: bool, shift: bool, selected: Option<usize>) {
        let grid_size = self.lan.inventory.grid.map_or(0, |grid| grid.size as u8);
        if (100..=109).contains(&slot) && usize::from(grid_size) != self.craft.size {
            return;
        }
        if slot != LAN_OUTSIDE_SLOT {
            self.audio.ui_click();
        }
        let selected = selected.and_then(|i| u8::try_from(i).ok());
        let revision = self.lan.inventory_revision;
        self.lan_send(Packet::Click { slot, right, shift, revision, grid_size, selected });
    }
    /// A chat line; players' messages wait out Chat Delay (v1.0 final F6).
    /// v1.8 Track 5: the line is styled text; a string is one too.
    pub(super) fn chat_line(&mut self, message: impl Into<voxelcraft::text::Text>) {
        let message = message.into();
        if super::console::is_player_chat(&message) {
            self.console.push_player_chat(message, self.settings.chat.delay);
        } else {
            self.console.push(message);
        }
    }
    pub(super) fn broadcast_chat(&mut self, message: impl Into<voxelcraft::text::Text>) {
        let message = message.into();
        self.chat_line(message.clone());
        if self.lan.messages.len() >= 64 {
            self.lan.messages.pop_front();
        }
        self.lan.messages.push_back(message);
    }
    /// v1.3 Track 3 (PLY-03d): sends a chat line to one player alone (host's
    /// console, a local split-screen seat sharing the console, or the owning
    /// LAN peer's `Packet::Chat`).
    pub(super) fn send_chat_to(
        &mut self,
        owner: voxelcraft::entity::PlayerId,
        message: impl Into<voxelcraft::text::Text>,
    ) {
        let message = message.into();
        if owner == voxelcraft::entity::PlayerId::HOST
            || self.spot_of(owner).is_some_and(|(_, name)| self.pads.seated(name))
        {
            self.chat_line(message);
            return;
        }
        // v1.12 Track 1: a guest in any level, or between levels.
        let Some((_, name)) = self.spot_of(owner) else { return };
        let name = name.to_owned();
        if let Some(peer) = self.lan.peers.iter_mut().find(|p| p.profile.as_deref() == Some(name.as_str())) {
            let _ = peer.connection.send(voxelcraft::lan::chat_packet(&message));
        }
    }
    pub(super) fn serialize_lan_profiles(&self) -> String {
        use std::borrow::Cow;
        // Keep the same agents array on disk. Borrow the offline records
        // so saving doesn't copy every past visitor's inventory.
        let dimension = self.host_dimension_now().name();
        let mut profiles: Vec<Cow<'_, Value>> = self
            .all_profiles()
            .into_iter()
            .map(|(name, b)| {
                let mut profile = super::agents::profile(name, b, dimension);
                if let Some((from, pos)) = self.parked_ride_origin(b.id) {
                    profile["dimension"] = json!(from.name());
                    profile["position"] = json!(pos.to_array());
                }
                Cow::Owned(profile)
            })
            .collect();
        profiles.extend(self.agents.offline.values().map(Cow::Borrowed));
        for p in &mut profiles {
            if let Some(pearls) = super::agents::profile_id(p).and_then(|id| self.saved_pearls(id)) {
                p.to_mut()[super::save::PEARLS_KEY] = pearls;
            }
        }
        serde_json::to_string(&profiles).unwrap()
    }
    pub(super) fn lan_console(&mut self, input: &str) -> Option<Result<String, String>> {
        if self.lan.client.is_some() {
            self.lan_send(if input.starts_with('/') {
                Packet::Command(input.into())
            } else {
                Packet::Chat(input.into())
            });
            return Some(Ok(String::new()));
        }
        if !input.starts_with('/') && self.lan.host.is_some() {
            self.broadcast_chat(format!("<{}> {input}", self.lan.profile));
            return Some(Ok(String::new()));
        }
        if let Some(value) = input.strip_prefix("/pvp ") {
            return Some(match value {
                "on" | "off" => {
                    self.lan.pvp = value == "on";
                    Ok(format!("PvP {value}"))
                }
                _ => Err("usage: /pvp on|off".into()),
            });
        }
        None
    }
    /// A guest leaves, for `reason` (v1.11 Track 1: a dedicated server
    /// logs it as `onDisconnect` does).
    fn leave_lan(&mut self, peer: &mut Peer, reason: &str) {
        if let Some(name) = &peer.profile {
            if self.server.is_some() {
                log::info!("{name} lost connection: {}", reason.replace('\n', " "));
            }
            self.lan.addresses.remove(name);
            // v1.10 Track 1: from whichever level it played in.
            self.bring_home(name);
            if let Some(bot) = self.agents.players.get_mut(name) {
                bot.active = false;
                bot.lan_guest = false;
                bot.credits_pending = false;
                bot.agent.session.stats.award(Custom::LeaveGame);
            }
            self.track_leaving(name, None);
            if let Some(bot) = self.agents.players.remove(name) {
                self.agents.offline.insert(name.clone(), super::agents::profile(name, &bot, self.dimension.name()));
            }
            let line = presence_line(&self.scoreboard, name, "%s left the game");
            self.broadcast_chat(line);
        }
    }
    /// v1.11 Track 2: disconnects a joined guest, its screen showing
    /// `reason` (`ServerCommonPacketListenerImpl.disconnect`).
    pub(super) fn disconnect_peer(&mut self, peer: &mut Peer, reason: &str) {
        self.leave_lan(peer, reason);
        peer.connection.close(reason);
        peer.dead = true;
    }
    pub(super) fn lan_owns(&self, profile: &str) -> bool {
        self.lan.peers.iter().any(|p| p.profile.as_deref() == Some(profile))
    }
    pub(super) fn poll_lan(&mut self) {
        if let Some(client) = &mut self.lan.client {
            let packets = match client.poll() {
                Ok(p) => p,
                Err(e) => {
                    self.lan.lost = Some(format!("Connection lost: {e}"));
                    return;
                }
            };
            // The first checked Welcome makes the host's snapshot current,
            // even when it has no custom levels. Keep it across trips and
            // ordinary pack reloads. Only the game thread publishes names.
            if !self.lan.welcomed
                && let Some(dimensions) = client.host_dimensions()
            {
                dimensions.install();
            }
            for packet in packets {
                match packet {
                    Packet::Welcome { seed, generation, dimension, id, options } => {
                        let Some(dimension) = self.lan.client.as_ref().and_then(|c| c.host_dimension(&dimension))
                        else {
                            self.lan.lost = Some("Invalid server dimension".into());
                            break;
                        };
                        self.lan.id = id;
                        let generation = Generation::from_prop(Some(&generation.to_string()));
                        self.reset_lan_world(Generator::with_options(seed, dimension, generation, options));
                        self.lan.welcomed = true;
                        let view = self.lan.offline_render_distance.unwrap_or(LAN_VIEW_MAX).clamp(2, LAN_VIEW_MAX);
                        self.lan_command(&format!("view {view}"));
                        self.lan.sent_look = None;
                        self.lan.sent_skin = None;
                    }
                    Packet::Chunk { pos, data } => self.world.receive_chunk(pos, data),
                    Packet::Edits { pos, cells } => self.world.receive_edits(pos, &cells),
                    Packet::State(state) => self.receive_lan_state(&state),
                    Packet::LecternPage { pos, open, page, count, text } => {
                        self.receive_lectern_page(pos, open, page as usize, count as usize, text);
                    }
                    Packet::InventoryPart { last, bytes } => {
                        if self.lan.inventory.push(last, &bytes).is_none() {
                            self.lan.lost = Some("Invalid server inventory".into());
                            break;
                        }
                    }
                    // v1.6 Track 5: a large scoreboard, applied when whole.
                    Packet::ScoreboardPart { last, bytes } => match self.lan.scoreboard_parts.push(last, &bytes) {
                        Ok(Some(board)) => self.apply_scoreboard_json(&board),
                        Ok(None) => {}
                        Err(()) => {
                            self.lan.lost = Some("Invalid server scoreboard".into());
                            break;
                        }
                    },
                    // v1.7 Track 1: the host's pack recipes and advancements,
                    // installed when whole.
                    p @ (Packet::PackRecipes { .. }
                    | Packet::PackAdvancements { .. }
                    | Packet::PackTags { .. }
                    | Packet::PackSoundSets { .. }
                    | Packet::DialogRegistryPart { .. }) => match self.lan.pack_parts.push(&p) {
                        Ok(true) => self.install_lan_packs(),
                        Ok(false) => {}
                        Err(()) => {
                            self.lan.lost = Some("Invalid server data packs".into());
                            break;
                        }
                    },
                    Packet::Map(map) => maps::apply(&mut self.world.maps.maps, &map),
                    // v1.5 Track 6 (DEF-04): another player's skin; one that
                    // can't be used is the default.
                    Packet::Skin { player, bytes } => {
                        if self.lan.skins.len() < MAX_SKINS || self.lan.skins.contains_key(&player) {
                            self.lan.skins.insert(player, PlayerSkin::decode(&bytes).unwrap_or_default());
                        }
                    }
                    Packet::Chat(message) => self.chat_line(&message),
                    // Suggestions for the latest edit or Tab in chat.
                    Packet::CommandSuggestions { id, start, words } => {
                        self.console.receive_suggestions(id, usize::from(start), words);
                    }
                    // v1.8 Track 5 (DEF-03): a chat line with its styles.
                    Packet::StyledChat(json) => self.chat_line(voxelcraft::text::decode(&json)),
                    // v1.7 Track 5 (DEF-03): the level's border and the
                    // host's tick rate.
                    Packet::WorldBorder(border) => self.world.border.apply(&border),
                    Packet::TickState { rate, frozen, steps } => self.tick_rate.apply(rate, frozen, steps),
                    // v1.8 Track 7 (DEF-03): the locator bar's waypoints,
                    // the host's dialog registry and its dialogs.
                    Packet::Waypoint(p) => self.receive_waypoint(&p),
                    // v1.12 Track 1: everyone on the host's list.
                    Packet::PlayerList(list) => self.across.tab = Some(list),
                    Packet::Latencies(list) => self.across.latency.receive(list),
                    // Sent straight back, as `handleKeepAlive` does.
                    Packet::KeepAlive(id) => {
                        if let Some(client) = &mut self.lan.client {
                            let _ = client.send(Packet::KeepAlive(id));
                        }
                    }
                    Packet::Dialog(shown) => {
                        let shown = match shown.map(|s| serde_json::from_str::<Value>(&s)) {
                            None => None,
                            Some(Ok(v)) => Some(v),
                            Some(Err(_)) => {
                                self.lan.lost = Some("Invalid server dialog".into());
                                break;
                            }
                        };
                        self.receive_lan_dialog(shown);
                    }
                    // v1.13 Track 11: from a mod's other half.
                    Packet::ModMessage { channel, data } => self.host_mod_message(&channel, &data),
                    Packet::Disconnect(reason) => {
                        self.lan.lost = Some(reason);
                        break;
                    }
                    _ => {
                        self.lan.lost = Some("Invalid server packet".into());
                        break;
                    }
                }
            }
            return;
        }
        let has_host = self.has_host();
        if let Some(host) = &mut self.lan.host {
            // v1.11 Track 0: a dedicated server isn't announced on the LAN
            // (Java's has no `LanServerPinger`).
            if has_host {
                let players = 1 + self.lan.peers.iter().filter(|p| p.profile.is_some()).count();
                host.announce(&self.world_name, players, &self.lan.status.mods);
            }
            // v1.11 Track 2: a dedicated server's `max-players` replaces the
            // LAN's 8; connections past it are told the server is full when
            // they say who they are (`canPlayerLogin`), so a few more may
            // wait for that.
            let (cap, full) = match &self.server {
                Some(server) => {
                    ((server.config.max_players as usize).saturating_add(8).min(1024), "The server is full!")
                }
                None => (LAN_GUESTS, LAN_FULL),
            };
            for _ in 0..8 {
                match host.accept() {
                    // v1.11 Track 3: room for status pings beside a full world.
                    Ok(Some(mut c)) if self.lan.peers.len() >= cap + STATUS_ROOM => c.close(full),
                    Ok(Some(c)) => self.lan.peers.push(Peer::new(c)),
                    _ => break,
                }
            }
        }
        let mut peers = std::mem::take(&mut self.lan.peers);
        let mut joined = peers.iter().filter(|p| p.profile.is_some()).count();
        // v1.11 Track 3: who a status ping lists, the host first, as the
        // advertisement counts them.
        let enable_status = self.server.as_ref().is_none_or(|s| s.config.enable_status);
        let show_names = enable_status && self.server.as_ref().is_none_or(|s| !s.config.hide_online_players);
        let online = joined + usize::from(has_host);
        let names: Option<Vec<String>> = (show_names && peers.iter().any(|p| p.profile.is_none())).then(|| {
            // v1.11 integration: a dedicated server has no host to list.
            let host = has_host.then(|| self.lan.profile.clone());
            host.into_iter().chain(peers.iter().filter_map(|p| p.profile.clone())).collect()
        });
        for index in 0..peers.len() {
            let peer = &mut peers[index];
            let mut packets = match peer.connection.poll() {
                Ok(p) => p,
                Err(_) => {
                    // A joined guest's leaving frees its slot for a later
                    // connection in this poll.
                    joined -= usize::from(peer.profile.is_some());
                    self.leave_lan(peer, "Connection lost");
                    peer.connection.close("Connection lost");
                    peer.dead = true;
                    continue;
                }
            };
            if peer.profile.is_none() && peer.connected.elapsed() > Duration::from_secs(5) {
                peer.connection.close("Handshake timed out");
                peer.dead = true;
                continue;
            }
            // v1.11 Track 2: a handshake that waited for a duplicate login's
            // old connection to close.
            if let Some(hello) = peer.retry_hello.take() {
                packets.insert(0, hello);
            }
            // v1.12 Track 2: only a guest's latest completion request is
            // answered, at most one a poll (`ServerCommandSuggestionsProvider`
            // keeps the last request and answers one a tick).
            if let Some(last) = packets.iter().rposition(|p| matches!(p, Packet::CommandSuggestion { .. })) {
                let mut i = 0;
                packets.retain(|p| {
                    i += 1;
                    i - 1 == last || !matches!(p, Packet::CommandSuggestion { .. })
                });
            }
            for packet in packets {
                let peer = &mut peers[index];
                if peer.profile.is_none() {
                    // v1.11 Track 3: a status ping, never a player.
                    if !enable_status && voxelcraft::lan::status::is_probe(&packet) {
                        // `ServerHandshakePacketListenerImpl` closes silently.
                        peer.dead = true;
                        break;
                    }
                    let status = || {
                        let Some(names) = &names else {
                            return self.lan.status.status_with_sample(online, Vec::new());
                        };
                        let seed = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_nanos() as u64);
                        self.lan.status.status(names, seed)
                    };
                    match peer.status.answer(&mut peer.connection, &packet, status) {
                        voxelcraft::lan::status::Answer::Answered => continue,
                        voxelcraft::lan::status::Answer::Closed => {
                            peer.dead = true;
                            break;
                        }
                        voxelcraft::lan::status::Answer::Join => {}
                    }
                    // v1.13 Track 11: a guest this server would turn away
                    // isn't told its mods, and only one whose mods fit goes
                    // on.
                    if peer.gate.is_fresh()
                        && let Ok(name) = voxelcraft::lan::handshake(&packet)
                        && let Err(reason) = self.server_admission(name, peer.address)
                    {
                        peer.connection.close(&reason);
                        peer.dead = true;
                        break;
                    }
                    let name = peer.gate.name().unwrap_or_default().to_owned();
                    let packet = match peer.gate.answer(&mut peer.connection, packet, &self.lan.status.mods) {
                        voxelcraft::lan::mods::Gated::Wait => continue,
                        voxelcraft::lan::mods::Gated::Join(hello) => hello,
                        voxelcraft::lan::mods::Gated::Refused { reason, line } => {
                            if let Some(line) = line {
                                log::info!("{name} can't join, their mods don't match: {line}");
                            }
                            peer.connection.close(&reason);
                            peer.dead = true;
                            break;
                        }
                    };
                    // v1.11 Track 2: on a dedicated server the same player
                    // joining again closes the old connection, once the new
                    // one may join (`disconnectAllPlayersWithProfile`).
                    if let Ok(name) = voxelcraft::lan::handshake(&packet)
                        && self.server.is_some()
                        && self.online_guests().iter().any(|n| n == name)
                    {
                        match self.server_admission(name, peer.address) {
                            Ok(()) => {
                                if !self.lan.kicks.iter().any(|(n, _)| n == name) {
                                    let reason = "You logged in from another location".to_string();
                                    self.lan.kicks.push((name.to_string(), reason));
                                }
                                peer.retry_hello = Some(packet);
                            }
                            Err(reason) => {
                                peer.connection.close(&reason);
                                peer.dead = true;
                            }
                        }
                        break;
                    }
                    let address = peer.address;
                    let result = voxelcraft::lan::handshake(&packet).map(str::to_owned).and_then(|name| {
                        // A dedicated server's `max-players` is checked in
                        // `admit_guest` (v1.11 Track 2).
                        if self.server.is_none() && joined >= LAN_GUESTS {
                            return Err(LAN_FULL.into());
                        }
                        self.admit_guest(&name, address)?;
                        self.resume_profile(&name)?;
                        if !self.agents.players.contains_key(&name) {
                            let turn = !self.has_host() && self.world_spawn_angle != [0.0; 2];
                            let bot = self.insert_new_player(&name, self.lan.mode);
                            if turn || bot.dimension.is_some() {
                                peer.turn(bot.agent.session.player.yaw, bot.agent.session.player.pitch);
                            }
                            if bot.agent.creative {
                                bot.agent.inventory = crate::inventory::Inventory::with_hotbar(&super::CREATIVE_HOTBAR);
                            }
                        }
                        // v1.0 R17d: `calculateGameModeForNewPlayer` with Java's
                        // Force Game Mode on: outside Hardcore, a returning guest
                        // without commands joins in the world's game mode.
                        // v1.11 Track 2: on a dedicated server, the operator
                        // level; Track 1: its `force-gamemode`.
                        let level = if self.server.is_some() {
                            self.player_level(&name)
                        } else {
                            voxelcraft::agent::PermissionLevel::guest(self.allow_commands, self.lan.cheats)
                        };
                        let forced = self.forced_game_mode(level);
                        let bot = self.agents.players.get_mut(&name).unwrap();
                        if let Some(mode) = forced
                            && bot.agent.session.mode != mode
                        {
                            bot.agent.set_mode(mode);
                        }
                        bot.active = true;
                        bot.lan_guest = true;
                        let id = bot.id.0;
                        let at = bot.agent.session.player.pos;
                        // v1.10 Track 1: back in the level it left.
                        let dimension = self.place_returning_guest(&name);
                        peer.connection
                            .send_login(&self.data_packs.dimensions, &self.world.generator, dimension, id)
                            .map_err(|e| e.to_string())?;
                        peer.dimension = dimension;
                        Ok((name, id, at))
                    });
                    match result {
                        Ok((name, id, at)) => {
                            joined += 1;
                            // v1.11 Track 1: `PlayerList.placeNewPlayer`'s line.
                            if let Some(server) = &self.server {
                                let address = match peer.connection.peer_address() {
                                    Some(a) if server.config.log_ips => format!("/{a}"),
                                    Some(_) => "<ip address withheld>".into(),
                                    None => "local".into(),
                                };
                                log::info!(
                                    "{name}[{address}] logged in with entity id {id} at ({:?}, {:?}, {:?})",
                                    at.x,
                                    at.y,
                                    at.z
                                );
                            }
                            peer.profile = Some(name.clone());
                            peer.mods = Arc::new(peer.gate.mods.halves());
                            peer.last_action = Instant::now();
                            if let Some(ip) = peer.address {
                                self.lan.addresses.insert(name.clone(), ip);
                            }
                            let line = presence_line(&self.scoreboard, &name, "%s joined the game");
                            self.broadcast_chat(line);
                        }
                        Err(reason) => {
                            peer.connection.close(&reason);
                            peer.dead = true;
                            break;
                        }
                    }
                    continue;
                }
                // v1.13: what comes of it is the guest's doing.
                let _by = self.mods_act_for(peer);
                // v1.10 Track 1: in the level the guest plays in.
                let flow = match peer.profile.as_deref().and_then(|n| self.place_of(n)) {
                    Some(super::guest_travel::Place::Level(i)) => self.with_level(i, |g| {
                        let flow = g.peer_packet(&mut peers[index], packet);
                        g.apply_packet_commands(&mut peers);
                        flow
                    }),
                    Some(super::guest_travel::Place::Trip(_)) => self.travelling_packet(peer, packet),
                    _ => self.peer_packet(peer, packet),
                };
                self.apply_packet_commands(&mut peers);
                let peer = &mut peers[index];
                if let PeerFlow::Leave(reason) = flow {
                    joined -= usize::from(peer.profile.is_some());
                    self.leave_lan(peer, reason.unwrap_or("Disconnected"));
                    if let Some(reason) = reason {
                        peer.connection.close(reason);
                    }
                    peer.dead = true;
                    break;
                }
            }
            let _ = peers[index].connection.flush();
        }
        peers.retain(|p| !p.dead);
        self.lan.peers = peers;
        // v1.11 Track 2: the idle timeout, then every disconnect commands
        // asked for while the guests' packets ran.
        self.kick_idle_guests();
        self.apply_admin_outputs();
        // v1.0 R17d: a guest's `/defaultgamemode` while the world is open.
        if std::mem::take(&mut self.lan.enforce_mode) {
            self.enforce_default_mode();
        }
        self.apply_command_outputs();
        while let Some(message) = self.lan.messages.pop_front() {
            for peer in &mut self.lan.peers {
                if peer.profile.is_some() {
                    let _ = peer.connection.send(voxelcraft::lan::chat_packet(&message));
                }
            }
        }
    }

    /// Command gameplay must finish before the next packet (which can be
    /// a respawn, another click or a disconnect). Give screen effects
    /// access to the peers too. Administration still removes connections
    /// only after the poll.
    fn apply_packet_commands(&mut self, peers: &mut Vec<Peer>) {
        if self.command_outputs.is_empty() && (self.unattended || self.across.deferred.is_empty()) {
            return;
        }
        std::mem::swap(&mut self.lan.peers, peers);
        self.apply_command_outputs();
        std::mem::swap(&mut self.lan.peers, peers);
    }

    /// v1.11 Track 0: whether player `name` may join, or the reason it may
    /// not, which the guest's disconnect screen shows. v1.11 Track 2: on a
    /// dedicated server, its bans, whitelist and player limit first
    /// (`PlayerList.canPlayerLogin`), from the guest's IP address.
    pub(super) fn admit_guest(&mut self, name: &str, address: Option<std::net::IpAddr>) -> Result<(), String> {
        self.server_admission(name, address)?;
        if (self.has_host() && name == self.lan.profile)
            || self.pads.seated(name)
            || self.agents.players.get(name).is_some_and(|b| b.active)
            // v1.10 Track 1: playing in another level, or between.
            || !matches!(self.place_of(name), None | Some(super::guest_travel::Place::Here))
        {
            return Err("Profile is already playing; choose a different local profile".into());
        }
        Ok(())
    }

    /// A packet from a guest that has joined, in the level it plays in.
    fn peer_packet(&mut self, peer: &mut Peer, packet: Packet) -> PeerFlow {
        if !names_data(&packet) {
            return self.guest_packet(peer, packet);
        }
        // v1.13: a guest who has the game keep too much waits.
        let name = peer.profile.clone().unwrap_or_default();
        let now = Instant::now();
        if !self.lan.keeping.may_add(&name, now) {
            if !matches!(packet, Packet::CommandSuggestion { .. }) {
                let _ = peer.connection.send(Packet::Chat("Error: That is too much new text; wait a while".into()));
            }
            return PeerFlow::Keep;
        }
        let before = interned::kept_here();
        let flow = self.guest_packet(peer, packet);
        self.lan.keeping.added(&name, interned::kept_here() - before, now);
        flow
    }

    fn guest_packet(&mut self, peer: &mut Peer, packet: Packet) -> PeerFlow {
        // v1.11 Track 2: chat, commands, clicks and edits are actions
        // (`resetLastActionTime`); a view distance or skin setting isn't.
        let action = match &packet {
            Packet::Chat(_)
            | Packet::CustomClick { .. }
            | Packet::Jigsaw(_)
            | Packet::CommandBlock(_)
            | Packet::StructureBlock(_)
            | Packet::SignUpdate { .. }
            | Packet::Click { .. }
            | Packet::Book { .. } => true,
            Packet::Command(c) => !c.starts_with("view ") && !c.starts_with("client_info "),
            _ => false,
        };
        if action {
            peer.last_action = Instant::now();
        }
        match packet {
            Packet::KeepAlive(id) => {
                if let Some(trip) = &mut peer.round_trip {
                    trip.answered(id, Instant::now());
                }
            }
            Packet::Input(input) => {
                if input.sequence > peer.input.sequence {
                    // v1.11 Track 2: a change of keys is an action
                    // (`handlePlayerInput`); turning alone isn't.
                    let held = |i: &Input| (i.forward, i.right, i.buttons, i.selected);
                    if held(&input) != held(&peer.input) {
                        peer.last_action = Instant::now();
                    }
                    peer.input = input;
                    peer.last_input = Instant::now();
                }
            }
            Packet::Chat(message) => {
                let clean: String = message.chars().filter(|c| !c.is_control()).take(256).collect();
                // v1.13 Track 5: a line a mod refuses reaches nobody.
                if self.mods_refuse_chat(peer.profile.as_deref().unwrap(), &clean) {
                    self.tell_too_much(peer);
                    return PeerFlow::Keep;
                }
                let line = format!("<{}> {clean}", peer.profile.as_deref().unwrap());
                self.broadcast_chat(&line);
            }
            // v1.8 Track 7: a guest's dialog button's custom action.
            Packet::CustomClick { id, payload } => {
                let payload = payload.and_then(|p| serde_json::from_str(&p).ok());
                let name = peer.profile.clone();
                self.received_custom_action(name.as_deref(), id, payload);
            }
            Packet::Command(command) => {
                if let Err(e) = self.remote_command(peer, &command) {
                    let _ = peer.connection.send(Packet::Chat(format!("Error: {e}")));
                }
            }
            // v1.13 Track 11: from a mod's client half.
            Packet::ModMessage { channel, data } => self.guest_mod_message(peer, &channel, &data),
            // A guest's chat edit or Tab, completed at its level.
            Packet::CommandSuggestion { id, command } => {
                let name = peer.profile.clone().unwrap_or_default();
                let _ = peer.connection.send(self.answer_completion(&name, id, &command));
            }
            Packet::Jigsaw(json) => {
                let sent = peer.command_edit.as_ref().and_then(|(data, n)| data.is_null().then_some(*n));
                let request = super::jigsaw_edit::Edit::submitted(&json, &mut peer.jigsaw_edit, sent);
                let result = request.ok_or_else(|| "That jigsaw isn't open for editing".to_string()).and_then(|edit| {
                    let name = peer.profile.as_deref().ok_or("No player was found")?;
                    self.apply_jigsaw(Some(name), edit)
                });
                if let Err(e) = result {
                    let _ = peer.connection.send(Packet::Chat(format!("Error: {e}")));
                }
            }
            // v1.5: a command block edit, too long for a `Command`.
            Packet::CommandBlock(json) => {
                if let Err(e) = self.remote_command(peer, &format!("commandblock {json}")) {
                    let _ = peer.connection.send(Packet::Chat(format!("Error: {e}")));
                }
            }
            Packet::StructureBlock(json) => {
                if let Some(request) = peer.structure_edit.as_ref().filter(|r| r.pending.is_none())
                    && let Some(answer) = super::structure_block_edit::decode_packet(&json, request.serial)
                    && let Some(name) = peer.profile.as_deref()
                {
                    let target = request.target;
                    peer.structure_edit = None;
                    if let super::structure_block_edit::Answer::Edit(action, edit) = answer
                        && let Some(line) = self.apply_structure_edit(Some(name), target, action, edit)
                    {
                        let _ = peer.connection.send(Packet::Chat(line));
                    }
                }
            }
            Packet::SignUpdate { serial, lines } => {
                let Some(SignRequest { cell, front, .. }) =
                    peer.sign_edit.filter(|r| r.sent && peer.sign_serial == serial)
                else {
                    let _ = peer.connection.send(Packet::Chat("Error: That sign isn't open for editing".into()));
                    return PeerFlow::Keep;
                };
                peer.sign_edit = None;
                let name = peer.profile.as_deref().unwrap();
                let protected = self.spawn_protection_for(name).is_some_and(|(spawn, radius)| {
                    super::server_lists::under_spawn_protection(cell, spawn, radius, true, true, false)
                });
                let bot = self.agents.players.get_mut(name).unwrap();
                if protected {
                    self.world.cancel_sign_edit(bot.id);
                    peer.overlay = Some(format!("{}, {}, {} is under spawn protection", cell.x, cell.y, cell.z));
                    return PeerFlow::Keep;
                }
                if let Err(e) = bot.agent.session.edit_sign(&mut self.world, cell, front, lines) {
                    let _ = peer.connection.send(Packet::Chat(format!("Error: {e}")));
                }
            }
            Packet::Click { slot, right, shift, revision, grid_size, selected } => {
                if !(100..=109).contains(&slot)
                    || peer
                        .profile
                        .as_ref()
                        .and_then(|n| self.agents.players.get(n))
                        .is_some_and(|b| b.agent.grid.size == usize::from(grid_size))
                {
                    let selected = selected.map(usize::from);
                    self.remote_click(peer, slot, right, shift, revision, selected);
                }
            }
            Packet::Book { pages, title, offhand } => {
                let bot = self.agents.players.get_mut(peer.profile.as_deref().unwrap()).unwrap();
                if !peer.can_edit_book(&bot.agent, offhand) {
                    let _ = peer.connection.send(Packet::Chat("Error: Book contents are unavailable".into()));
                    return PeerFlow::Keep;
                }
                let book = Command::Book { pages, title, offhand };
                if let Err(e) = bot.agent.execute(book, &mut self.world, &mut self.mobs.entities, &[]) {
                    let _ = peer.connection.send(Packet::Chat(format!("Error: {e}")));
                }
            }
            // v1.5 Track 6 (DEF-04): the guest's own skin, for every
            // player; one that can't be used is the default.
            Packet::Skin { bytes, .. } => {
                let name = peer.profile.clone().unwrap();
                self.lan.skins.insert(name, PlayerSkin::decode(&bytes).unwrap_or_default());
            }
            Packet::Disconnect(_) => return PeerFlow::Leave(None),
            _ => return PeerFlow::Leave(Some("Invalid client packet")),
        }
        PeerFlow::Keep
    }

    /// v1.10 Track 1: a packet from a guest between levels: what it does
    /// with no level waits until it arrives (its input is kept, its chat
    /// goes out, and the end of its credits sends it on).
    fn travelling_packet(&mut self, peer: &mut Peer, packet: Packet) -> PeerFlow {
        match packet {
            Packet::Command(command) if command == "credits_done" => {
                let name = peer.profile.clone().unwrap_or_default();
                self.credits_done(&name);
                PeerFlow::Keep
            }
            // v1.13 Track 13: and a dialog is answered as anywhere.
            p @ (Packet::Input(_)
            | Packet::Chat(_)
            | Packet::Skin { .. }
            | Packet::KeepAlive(_)
            | Packet::CommandSuggestion { .. }
            | Packet::ModMessage { .. }
            | Packet::CustomClick { .. }) => self.peer_packet(peer, p),
            Packet::Disconnect(_) => PeerFlow::Leave(None),
            Packet::Dimensions(_) => PeerFlow::Leave(Some("Invalid client packet")),
            _ => PeerFlow::Keep,
        }
    }

    /// The chests LAN players have open.
    /// v1.0 Track 9: the vehicle stores LAN peers have open.
    pub(super) fn open_vehicles(&self) -> impl Iterator<Item = u32> + '_ {
        // v1.10 Track 1: of the guests in the level swapped in.
        let here = |p: &&Peer| {
            let bot = p.profile.as_ref().and_then(|n| self.agents.players.get(n));
            bot.is_some_and(|b| b.agent.session.mode.can_interact())
        };
        self.lan.peers.iter().filter(|p| p.open).filter(here).filter_map(|p| match p.body.container() {
            Container::Minecart(id) => Some(id),
            _ => None,
        })
    }

    /// v1.3 (MOB-05c): closes any LAN guest's trading screen for merchant `id`
    /// when `TradeWithPlayerGoal.stop` ends trading.
    pub(super) fn close_lan_trading(&mut self, id: u64) {
        let mut peers = std::mem::take(&mut self.lan.peers);
        for peer in &mut peers {
            // v1.11 integration: the guests in the level swapped in, which
            // can be one the host isn't in.
            let here = peer.profile.as_ref().is_some_and(|n| self.agents.players.contains_key(n));
            if here && peer.open && peer.body.container() == Container::Trading(id) {
                self.peer_close(peer);
            }
        }
        self.lan.peers = peers;
    }

    pub(super) fn open_chests(&self) -> impl Iterator<Item = IVec3> + '_ {
        // v1.10 Track 1: of the guests in the level swapped in.
        let here = |p: &&Peer| {
            p.profile
                .as_ref()
                .and_then(|n| self.agents.players.get(n))
                .is_some_and(|bot| bot.agent.session.mode.can_interact())
        };
        self.lan.peers.iter().filter(|p| p.open).filter(here).filter_map(|p| match p.body.container() {
            Container::Chest(pos) | Container::EnderChest(pos) => Some(pos),
            _ => None,
        })
    }

    /// Opens screen `container` for a LAN player, as their click would.
    fn peer_open(&mut self, peer: &mut Peer, container: Container) {
        let Some(name) = peer.profile.clone() else { return };
        if peer.open {
            return;
        }
        let Some(bot) = self.agents.players.get_mut(&name) else { return };
        let session = &mut bot.agent.session;
        if session.vitals.is_dead() || (!session.mode.can_interact() && !container.spectators_see(&self.world)) {
            return;
        }
        let present = match container {
            Container::Chest(p) => self.world.chest(p).is_some(),
            Container::Furnace(p) => self.world.furnace(p).is_some(),
            Container::Brewing(p) => self.world.brewing_stand(p).is_some(),
            Container::Trading(id) => session.begin_trade(&mut self.mobs.entities, id),
            _ => true,
        };
        if !present {
            return;
        }
        if peer.sign_edit.take().is_some() {
            self.world.cancel_sign_edit(bot.id);
        }
        peer.lectern = Default::default();
        let container = match (container, session.player.vehicle) {
            (Container::Inventory, Some(id)) if self.mobs.entities.vehicle_slots(id).is_some_and(|s| !s.is_empty()) => {
                Container::Minecart(id)
            }
            _ => container,
        };
        if matches!(container, Container::CraftingTable(_)) {
            bot.agent.grid = Grid::new(3);
        }
        session.cancel_mining();
        session.cancel_consumption();
        let (id, at) = (session.id, session.player.pos);
        peer.body.let_go();
        peer.body.container = container;
        peer.open = true;
        if let Container::Chest(pos) | Container::EnderChest(pos) = container
            && session.mode.can_interact()
            && self.world.get_block(pos).is_some_and(crate::entity::nether::guarded_by_piglins)
        {
            self.mobs.entities.piglins_notice(id, at, true, &self.world);
        }
    }

    /// Closes a LAN player's screen, returning its grid and work slots.
    fn peer_close(&mut self, peer: &mut Peer) {
        if let Some(bot) = peer.profile.as_ref().and_then(|n| self.agents.players.get_mut(n)) {
            if peer.open {
                bot.agent.close_menu(&mut self.mobs.entities);
            }
            if peer.sign_edit.is_some() {
                self.world.cancel_sign_edit(bot.id);
            }
        }
        peer.forget_menu();
    }

    /// A guest's Respawn (or Spectate World), through
    /// [`Game::respawn_from_screen`]. v1.2 Track 5 (PLY-03c): a respawn
    /// waiting for its bed's ground is asked again each tick (`drive_lan`).
    fn peer_respawn(&mut self, peer: &mut Peer, name: &str) {
        if self.agents.players.get(name).is_some_and(|b| b.agent.session.vitals.is_dead()) {
            self.peer_close(peer);
        }
        let Some(missing) = self.respawn_from_screen(name) else { return };
        if missing {
            let _ = peer.connection.send(Packet::Chat(super::dimension::NO_RESPAWN_BLOCK.into()));
        }
        if let Some(bot) = self.agents.players.get(name) {
            let player = &bot.agent.session.player;
            peer.turn(player.yaw, player.pitch);
            // `drive_lan` holds the peers outside the level while it runs.
            // Address this connection directly, including on a delayed arrival.
            if let Some(sound) = self.anchor_respawn_sound(&bot.agent.session) {
                peer.show(super::server_commands::sound_to_json(&sound));
            }
        }
        peer.body = Body::default();
        peer.forget_menu();
    }

    fn remote_command(&mut self, peer: &mut Peer, command: &str) -> Result<(), String> {
        match command {
            "attack_down" | "attack_up" | "use_down" | "use_up" => {
                if peer.edges.len() >= 64 {
                    return Err("Too many queued button edges".into());
                }
                peer.edges.push((if command.starts_with("attack") { 8 } else { 16 }, command.ends_with("down")));
            }
            // v1.0 R17c: the guest's Skin Customization and Main Hand
            // (`ServerboundClientInformationPacket`).
            c if let Some(look) = parse_client_info(c) => {
                if let Some(bot) = peer.profile.as_ref().and_then(|n| self.agents.players.get_mut(n)) {
                    bot.look = look;
                }
            }
            // v1.14 Track 9: a spectator's wheel and its menu's teleport
            // (`ServerboundTeleportToEntityPacket`).
            c if let Some(speed) = c.strip_prefix("fly_speed ") => {
                let name = peer.profile.clone().unwrap_or_default();
                self.guest_fly_speed(&name, speed)?;
            }
            c if let Some(to) = c.strip_prefix("spectator_teleport ") => {
                let name = peer.profile.clone().unwrap_or_default();
                self.with_command_server(Some(&name), |server, i| server.spectator_teleport(i, to));
            }
            c if c.starts_with("view ") => {
                let view = c[5..].trim().parse::<i32>().map_err(|_| "Bad view distance".to_string())?;
                peer.view = view.clamp(2, LAN_VIEW_MAX);
            }
            // v1.0 second gap round R15: riding, the guest's inventory key
            // opens the vehicle's store (Java's `OPEN_INVENTORY`).
            "inventory" => {
                let vehicle = peer
                    .profile
                    .as_ref()
                    .and_then(|n| self.agents.players.get(n))
                    .and_then(|b| b.agent.session.player.vehicle);
                let container =
                    self.mobs.entities.ridden_store(vehicle).map_or(Container::Inventory, Container::Minecart);
                self.peer_open(peer, container)
            }
            "close" => self.peer_close(peer),
            // v1.4 Track 1: the guest opened its Statistics screen
            // (`ServerboundClientCommandPacket`, `REQUEST_STATS`).
            "statistics" => peer.statistics_wanted = true,
            c if c.starts_with("recipe_") => self.remote_recipe_book(peer, c)?,
            // v0.18 Track 2: the guest typed in an anvil's name box
            // (`ServerboundRenameItemPacket`).
            c if let Some(name) = super::anvil::parse_rename(c) => {
                let Some(profile) = peer.profile.clone() else { return Ok(()) };
                if peer.open
                    && matches!(peer.body.container, Container::Anvil(_))
                    && let Some(bot) = self.agents.players.get_mut(&profile)
                    && !bot.agent.session.set_anvil_name(name)
                {
                    return Err("Invalid item name".into());
                }
            }
            // v1.0 final track F1: a guest's drags, double clicks and
            // number, swap-hands and drop keys over its screen's slots.
            c if c.starts_with("drag ")
                || c.starts_with("collect ")
                || c.starts_with("slot_swap ")
                || c.starts_with("slot_clone ")
                || c.starts_with("slot_throw ") =>
            {
                self.remote_screen_click(peer, c)?
            }
            c if peer.note_menu_shown(c) => {}
            "swap" => {
                let name = peer.profile.clone().unwrap_or_default();
                self.agent_hands(&name, &mut peer.body, |h| {
                    h.swap_hands();
                });
            }
            "pick" => {
                if !peer.open
                    && let Some(bot) = peer.profile.as_ref().and_then(|name| self.agents.players.get_mut(name))
                {
                    use voxelcraft::session::interact::Pick;
                    // A turn or hotbar key just before the click may not have
                    // reached drive_lan yet. Movement still waits for the tick.
                    if peer.input.sequence > peer.applied {
                        peer.apply_aim(&mut bot.agent, peer.input);
                    }
                    match bot.agent.session.pick_block(bot.agent.selected, &self.world) {
                        Some(Pick::Select(i)) => {
                            bot.agent.selected = i;
                            // Don't let that pre-click input undo the pick.
                            peer.input.selected = i as u8;
                            if peer.body.actions.select(i) {
                                bot.agent.session.cancel_consumption();
                            }
                        }
                        Some(Pick::Replaced) => peer.body.actions.reset(),
                        None => {}
                    }
                }
            }
            "drop" | "drop_stack" => {
                let name = peer.profile.clone().unwrap_or_default();
                self.drop_agent_selected(&name, &mut peer.body, command == "drop_stack");
            }
            "respawn" => {
                let name = peer.profile.as_deref().unwrap().to_owned();
                self.peer_respawn(peer, &name);
            }
            // v1.10 Track 1: the guest's End credits are over.
            "credits_done" => {
                let name = peer.profile.as_deref().unwrap().to_owned();
                self.credits_done(&name);
            }
            "lectern_close" => peer.lectern = Default::default(),
            // v1.14 Track 7: Leave Bed.
            "leave_bed" => {
                let name = peer.profile.as_deref().unwrap();
                if let Some(bot) = self.agents.players.get_mut(name) {
                    bot.agent.session.sleeping = None;
                }
            }
            // v0.15 Track B: the book editor and lectern buttons, through
            // the same CLI commands and session rules.
            c if c.starts_with("book ") || c.starts_with("lectern ") => {
                let parsed = Command::parse(c)?;
                let name = peer.profile.as_deref().unwrap();
                if let Command::Lectern(pos, _) = &parsed
                    && (!peer.lectern.reading(*pos, &self.world)
                        || !self.agents.players[name].agent.session.mode.can_interact())
                {
                    return Err("That lectern isn't open".into());
                }
                let protection = self.spawn_protection_for_connection(name, false);
                let bot = self.agents.players.get_mut(name).unwrap();
                bot.agent.session.protected_spawn = protection;
                if let Command::Book { offhand, .. } = &parsed
                    && !peer.can_edit_book(&bot.agent, *offhand)
                {
                    return Err("Book contents are unavailable".into());
                }
                bot.agent.execute(parsed, &mut self.world, &mut self.mobs.entities, &[]).map_err(|e| e.to_string())?;
            }
            // v1.5 Track 4: the edit screen's Done, checked as Java's
            // `handleSetCommandBlock` checks it. v1.6 Track 6: against the
            // guest's permissions as they are now, and only in the dimension
            // the screen was opened in.
            c if c.starts_with("commandblock ") => {
                let v: Value = serde_json::from_str(&c["commandblock ".len()..]).map_err(|e| e.to_string())?;
                let (target, dimension, edit) =
                    super::command_block_edit::edit_from_json(&v).ok_or("Bad command block edit")?;
                if !super::command_block_edit::same_dimension(dimension, self.dimension) {
                    return Ok(());
                }
                let name = peer.profile.as_deref().unwrap();
                let bot = self.agents.players.get(name).unwrap();
                let level = self.player_level(name);
                let allowed = super::command_block_edit::game_master(level, bot.agent.session.mode);
                if let Some(mut line) = self.apply_command_edit(allowed, target, &edit) {
                    // A long command's echo is cut to what a chat packet carries.
                    let mut end = line.len().min(1024);
                    while !line.is_char_boundary(end) {
                        end -= 1;
                    }
                    line.truncate(end);
                    let _ = peer.connection.send(Packet::Chat(line));
                }
            }
            _ => {
                if !command.starts_with('/') {
                    return Err("Unknown LAN action".into());
                }
                // v1.0 R17d: a guest's level (`getCustomPermissionLevel`):
                // `GAMEMASTER` with Command Access while the world allows
                // commands, else level 0. A command above it doesn't exist
                // for them, as in Java (`/save-all` needs the owner).
                // v1.11 Track 2: on a dedicated server, the guest's operator
                // level (`ops.json`).
                let name = peer.profile.clone().unwrap_or_default();
                // v1.13 Track 7: unless a mod refuses it.
                if !self.command_typed(Some(&name), command) {
                    self.tell_too_much(peer);
                    return Ok(());
                }
                let level = self.player_level(&name);
                // `SeedCommand`: everyone's on an integrated server, level 2
                // on a dedicated one.
                let dedicated_seed = self.server.is_some()
                    && command.trim().trim_start_matches('/').split_whitespace().next() == Some("seed")
                    && level < voxelcraft::agent::PermissionLevel::Gamemasters;
                if !level.allows(command) || dedicated_seed {
                    for line in voxelcraft::agent::unknown_command(command) {
                        let _ = peer.connection.send(Packet::Chat(line));
                    }
                    return Ok(());
                }
                if let Some(lines) = self.help_command(level, super::server_admin::Caller::Guest(&name), command) {
                    for line in lines {
                        peer.command_feedback(&line);
                    }
                    return Ok(());
                }
                // v1.11 Track 2: the operator commands (`/kick`, and a
                // dedicated server's `/op`, `/ban`, `/whitelist`, ...).
                if let Some(lines) = self.admin_command(super::server_admin::Caller::Guest(&name), command) {
                    for line in lines {
                        let _ = peer.connection.send(voxelcraft::lan::chat_packet(&line));
                    }
                    return Ok(());
                }
                // v1.4 Track 5: their effects wait until every guest is back
                // among the peers ([`Game::apply_command_outputs`]).
                let players = self.command_players();
                // v1.11 integration: on a dedicated server an operator's
                // world commands run as the console's do, there being no
                // host to keep them for.
                let world = self.server.is_some()
                    && Command::parse(command).is_ok_and(|c| {
                        matches!(
                            c,
                            Command::Time(_)
                                | Command::TimeAdd(_)
                                | Command::TimeQuery(_)
                                | Command::Weather(..)
                                | Command::Difficulty(_)
                                | Command::GameRule { .. }
                                | Command::Seed
                                | Command::SetWorldSpawn(_)
                        )
                    });
                if world
                    || voxelcraft::commands::handles(command, &players)
                    || voxelcraft::commands::turns(command, &players)
                {
                    let reply = self.run_server_command(Some(&name), level, command);
                    // v1.8 Track 5: errors styled, as the host's own are.
                    let errors = reply.error_texts();
                    // v1.12 Track 6: with Java's styles.
                    let feedback = reply.feedback_texts().into_iter();
                    for line in feedback.chain(errors) {
                        peer.command_feedback(&line);
                    }
                    return Ok(());
                }
                let parsed = Command::parse(command)?;
                if let Command::DefaultGameMode(mode) = parsed {
                    // The other guests are out of `lan.peers` while this one's
                    // packets run: the game mode is enforced once they're back.
                    self.default_mode = mode;
                    self.lan.mode = mode;
                    self.lan.enforce_mode = self.enforces_default_mode();
                    let line = format!("The default game mode is now {}", super::commands::long_mode_name(mode));
                    let _ = peer.connection.send(Packet::Chat(line));
                    return Ok(());
                }
                if !parsed.cheat() {
                    return Err("Only cheat commands are accepted here".into());
                }
                if matches!(
                    parsed,
                    Command::Dimension(_)
                        | Command::GameRule { .. }
                        | Command::Difficulty(_)
                        | Command::SetWorldSpawn(_)
                        | Command::Seed
                        | Command::LocateStructure(_)
                        | Command::LocateBiome(_)
                ) {
                    return Err("This command is host-only".into());
                }
                let name = peer.profile.as_deref().unwrap();
                // v1.11 Track 0: a dedicated server's absent host is in nobody's way.
                // v1.12 Track 1: nor is a host in another level.
                let host: Vec<DVec3> = self.host_present().then_some(self.session.player.pos).into_iter().collect();
                self.agents.players.get_mut(name).unwrap().agent.execute_with_rules(
                    parsed,
                    &self.gamerules,
                    &mut self.world,
                    &mut self.mobs.entities,
                    &host,
                )?;
            }
        }
        Ok(())
    }

    /// v0.18 Track 5: a guest's recipe book (`ServerboundPlaceRecipePacket`,
    /// `ServerboundRecipeBookSeenRecipePacket` and
    /// `ServerboundRecipeBookChangeSettingsPacket`): `recipe_place <id> max|one`,
    /// `recipe_seen <id>` and `recipe_settings <book> <open> <filtering>`.
    fn remote_recipe_book(&mut self, peer: &mut Peer, command: &str) -> Result<(), String> {
        use voxelcraft::crafting::book::RecipeId;
        let Some(name) = peer.profile.clone() else { return Ok(()) };
        let words: Vec<&str> = command.split_whitespace().collect();
        let recipe =
            |w: Option<&&str>| w.and_then(|w| RecipeId::from_name(w)).ok_or_else(|| "Unknown recipe".to_string());
        match words.first().copied() {
            Some("recipe_place") => {
                let id = recipe(words.get(1))?;
                let max = words.get(2) == Some(&"max");
                let Some(session) = self.agents.players.get(&name).map(|b| &b.agent.session) else { return Ok(()) };
                if !peer.open
                    || !peer.body.container.still_valid(session, &self.world, &self.mobs.entities)
                    || session.vitals.is_dead()
                {
                    return Ok(());
                }
                let selected = self.agents.players.get(&name).map_or(0, |b| b.agent.selected);
                let mut container = peer.body.container;
                let _ = self.agent_screen(&name, &mut container, |s| s.place_recipe(id, max, selected));
                peer.body.container = container;
            }
            Some("recipe_seen") => {
                let id = recipe(words.get(1))?;
                if let Some(bot) = self.agents.players.get_mut(&name) {
                    bot.agent.session.recipe_book.mark_seen(id);
                }
            }
            Some("recipe_settings") => {
                let book =
                    words.get(1).and_then(|b| super::recipe_book::book_from_name(b)).ok_or("Unknown recipe book")?;
                let flag = |i: usize| words.get(i).map(|w| *w == "1").ok_or("Bad recipe book settings");
                let (open, filtering) = (flag(2)?, flag(3)?);
                if let Some(bot) = self.agents.players.get_mut(&name) {
                    bot.agent.session.recipe_book.set_open(book, open);
                    bot.agent.session.recipe_book.set_filtering(book, filtering);
                }
            }
            _ => return Err("Unknown recipe book command".into()),
        }
        Ok(())
    }

    /// v1.0 final track F1: the guest's `drag KIND SLOT...`, `collect SLOT
    /// RIGHT`, `slot_swap SLOT KEY` (0..8 or 40) and `slot_throw SLOT WHOLE`
    /// on the host's copy of its screen.
    fn remote_screen_click(&mut self, peer: &mut Peer, command: &str) -> Result<(), String> {
        let mut words = command.split_whitespace();
        let verb = words.next().unwrap_or_default();
        let kind = if verb == "drag" {
            Some(super::clicks::parse_drag_word(words.next().unwrap_or_default()).ok_or("Bad drag")?)
        } else {
            None
        };
        let numbers: Vec<u16> =
            words.map(|w| w.parse::<u16>().map_err(|_| "Bad slot".to_string())).collect::<Result<_, _>>()?;
        if numbers.is_empty() || numbers.len() > 64 {
            return Err("Bad slot".into());
        }
        if !peer.open || peer.menu_unseen() {
            return Ok(());
        }
        let Some(name) = peer.profile.clone() else { return Ok(()) };
        let Some(session) = self.agents.players.get(&name).map(|b| &b.agent.session) else { return Ok(()) };
        if !session.mode.can_interact()
            || !peer.body.container.still_valid(session, &self.world, &self.mobs.entities)
            || session.vitals.is_dead()
        {
            return Ok(());
        }
        let (container, mode, size) = (peer.body.container, session.mode, self.agents.players[&name].agent.grid.size);
        // v1.6: drags, collects, swaps and throws take palette cells as
        // clicks do, so the same operator check applies to them.
        let game_master = super::command_block_edit::game_master(self.player_level(&name), mode);
        let decode = |n: u16| decode_slot(n, container, mode, size).filter(|s| palette_pick_allowed(*s, game_master));
        let mut container = peer.body.container;
        let done = match (verb, kind) {
            ("drag", Some(kind)) => {
                let slots: Vec<SlotRef> = numbers.iter().filter_map(|n| decode(*n)).collect();
                self.agent_screen(&name, &mut container, |s| s.drag(&slots, kind))
            }
            ("collect", _) => {
                let Some(slot) = decode(numbers[0]) else { return Ok(()) };
                let right = numbers.get(1) == Some(&1);
                self.agent_screen(&name, &mut container, |s| s.pickup_all(slot, right))
            }
            ("slot_swap", _) => {
                let Some(slot) = decode(numbers[0]) else { return Ok(()) };
                let key = match numbers.get(1) {
                    Some(&k) if k < 9 => Some(k as usize),
                    Some(40) => None,
                    _ => return Err("Bad swap key".into()),
                };
                self.agent_screen(&name, &mut container, |s| s.swap_slot(slot, key))
            }
            // v1.13 Track 4: the middle button on a mod's menu.
            ("slot_clone", _) if matches!(container, Container::Mod(_)) => {
                let Some(slot) = decode(numbers[0]) else { return Ok(()) };
                self.agent_screen(&name, &mut container, |s| s.clone_slot(slot))
            }
            ("slot_throw", _) => {
                let Some(slot) = decode(numbers[0]) else { return Ok(()) };
                let whole = numbers.get(1) == Some(&1);
                self.agent_screen(&name, &mut container, |s| s.throw_slot(slot, whole))
            }
            _ => return Err("Bad screen click".into()),
        };
        peer.body.container = container;
        for request in done.map(|(_, r)| r).unwrap_or_default() {
            match request {
                super::screen::Request::Close => self.peer_close(peer),
            }
        }
        Ok(())
    }

    fn remote_click(
        &mut self,
        peer: &mut Peer,
        encoded: u16,
        right: bool,
        shift: bool,
        revision: u32,
        selected: Option<usize>,
    ) {
        if !peer.open || peer.menu_unseen() {
            return;
        }
        let Some(name) = peer.profile.clone() else { return };
        let Some(session) = self.agents.players.get(&name).map(|b| &b.agent.session) else { return };
        if !session.mode.can_interact()
            && decode_slot(encoded, peer.body.container, session.mode, 0) == Some(SlotRef::BeaconCancel)
        {
            self.peer_close(peer);
            return;
        }
        if !session.mode.can_interact()
            || !peer.body.container.still_valid(session, &self.world, &self.mobs.entities)
            || session.vitals.is_dead()
        {
            return;
        }
        // During a multipart update the guest can still see slots from before
        // a substantial change. Small updates keep ordinary rapid clicks ordered.
        if peer.inventory.awaiting_large_update(revision) {
            return;
        }
        if encoded == LAN_OUTSIDE_SLOT {
            if !peer.inventory.cursor_matches(revision, session.inventory.cursor) {
                return;
            }
            let s = &mut self.agents.players.get_mut(&name).unwrap().agent.session;
            voxelcraft::session::storage::toss_cursor(s, &mut self.mobs.entities, right);
            return;
        }
        let size = self.agents.players[&name].agent.grid.size;
        let Some(slot) = decode_slot(encoded, peer.body.container, session.mode, size) else { return };
        // v1.6 Track 6: the host refuses a creative pick the guest's screen
        // couldn't offer: an Operator Utilities item for a guest who isn't an
        // operator in Creative now (decoding already refuses palette slots
        // outside Creative).
        let level = self.player_level(&name);
        if !palette_pick_allowed(slot, super::command_block_edit::game_master(level, session.mode)) {
            return;
        }
        // v0.18 Track 4: creative cells take shift with a stack held too.
        let quick =
            shift && (session.inventory.cursor.is_none() || matches!(slot, SlotRef::Palette(_) | SlotRef::Destroy));
        let mut container = peer.body.container;
        let done = self.agent_screen(&name, &mut container, |s| {
            if quick {
                s.quick_move_with(slot, right)
            } else {
                s.click_slot_selected(slot, right, selected);
            }
        });
        peer.body.container = container;
        for request in done.map(|(_, r)| r).unwrap_or_default() {
            match request {
                super::screen::Request::Close => self.peer_close(peer),
            }
        }
    }
    pub(super) fn drive_lan(&mut self, dt: f64) {
        // Runs in each attended dimension, including a solo game. A
        // disconnect, level change, death or walk out of reach releases
        // the editor without waiting for a sign update packet.
        let host = self.host_here();
        self.world.retain_sign_editors(|id, p| {
            if id == voxelcraft::entity::PlayerId::HOST {
                host && self.session.can_keep_editing_sign(p)
            } else {
                self.agents.players.values().any(|b| b.active && b.id == id && b.agent.session.can_keep_editing_sign(p))
            }
        });
        self.mobs.entities.pvp = self.lan.host.is_some() && self.lan.pvp;
        // v1.10 Track 1: a guest that came along on the host's trip waits
        // for the host to arrive; the others play on.
        let waiting = self.arrival.is_some() && !self.unattended;
        let mut peers = std::mem::take(&mut self.lan.peers);
        for peer in &mut peers {
            let Some(name) = peer.profile.clone() else {
                continue;
            };
            let _by = self.mods_act_for(peer);
            // v1.2 Track 5 (PLY-03c): a respawn waiting for its bed's ground.
            if self.agents.players.get(&name).is_some_and(|b| b.active && b.screen_respawn) {
                self.peer_respawn(peer, &name);
            }
            let Some(bot) = self.agents.players.get_mut(&name).filter(|b| b.active && !(waiting && b.follows_host))
            else {
                continue;
            };
            if peer.sign_edit.is_some_and(|r| !self.world.editing_sign(bot.id, r.cell, r.front)) {
                peer.sign_edit = None;
            }
            let input = if peer.last_input.elapsed() < Duration::from_millis(500) {
                peer.input
            } else {
                Input { sequence: peer.input.sequence, ..Default::default() }
            };
            peer.apply_aim(&mut bot.agent, input);
            bot.agent.session.player.flying = bot.agent.session.player.can_fly && input.buttons & 32 != 0;
            if bot.agent.session.sleeping.is_some() && input.buttons & 1 != 0 {
                bot.agent.session.sleeping = None;
            }
            if bot.agent.session.vitals.is_dead() || peer.open || bot.agent.session.sleeping.is_some() {
                bot.agent.session.cancel_mining();
                bot.agent.hold(Default::default(), false, false);
            } else {
                bot.agent.hold(input.movement(), false, false);
            }
            // Close destroyed or out-of-reach containers before accepting any more clicks.
            if peer.open {
                let session = &self.agents.players[&name].agent.session;
                if session.vitals.is_dead()
                    || !peer.body.container.still_valid(session, &self.world, &self.mobs.entities)
                {
                    self.peer_close(peer);
                }
            }
            if !peer.open
                && peer.sign_edit.is_none()
                && !self.agents.players[&name].agent.session.vitals.is_dead()
                && self.agents.players[&name].agent.session.sleeping.is_none()
            {
                let transitions = button_transitions(peer.previous_buttons, &peer.edges, input.buttons);
                let fighter = PlayerRef::Agent(name.clone());
                let mut requests = Vec::new();
                for (bit, pressed) in transitions {
                    // v1.14 Track 9: a spectator's click.
                    if bit == 8 && pressed && self.spectator_attack(Some(&name)).is_some() {
                        continue;
                    }
                    if bit != 8 && pressed && self.spectator_use(Some(&name)) {
                        continue;
                    }
                    let done = if bit == 8 {
                        let (slot, sprint, interact) = self.agent_attack_context(&name);
                        let hit = pressed && interact && self.attack_lan_player(&fighter, slot, sprint);
                        self.agent_hands(&name, &mut peer.body, |h| h.attack_button(pressed, hit))
                    } else {
                        self.agent_hands(&name, &mut peer.body, |h| h.use_button(pressed))
                    };
                    requests.extend(done.map(|(_, r)| r).unwrap_or_default());
                }
                let aiming = self.agent_aiming_at_target(&name, &peer.body);
                if let Some((_, r)) = self.agent_hands(&name, &mut peer.body, |h| h.act(true, dt, aiming)) {
                    requests.extend(r);
                }
                let mut used = None;
                for request in requests {
                    use super::hands::Request;
                    use voxelcraft::session::interact::Used;
                    match request {
                        Request::Popup(text) => {
                            let _ = peer.connection.send(Packet::Chat(text));
                        }
                        // v1.11 Track 2: spawn protection's overlay message.
                        Request::Overlay(text) => peer.overlay = Some(text),
                        Request::ActionBar(text) => peer.show(super::server_commands::title_to_json(
                            &voxelcraft::commands::TitleChange::ActionBar(text.into()),
                        )),
                        Request::StopSprint => self.stop_sprint(&name),
                        Request::Smash(smash) => {
                            if let Some(id) = self.agents.players.get(&name).map(|b| b.id) {
                                self.smash_players(id, &smash);
                            }
                        }
                        Request::Sweep { target_box, strength, held } => {
                            self.sweep_lan_players(&PlayerRef::Agent(name.clone()), target_box, strength, held);
                        }
                        Request::Open(Used::OpenMerchant(id)) => {
                            self.peer_open(peer, Container::Trading(id));
                        }
                        Request::Open(Used::OpenVehicle(id)) => {
                            self.peer_open(peer, Container::Minecart(id));
                        }
                        Request::Open(Used::Screen { cell, .. } | Used::Bed { cell }) => used = Some(cell),
                        // `openTextEdit`: only this editor's serial and
                        // four literal lines come back in SignUpdate.
                        Request::Open(Used::EditSign { cell, front }) => {
                            peer.lectern = Default::default();
                            peer.sign_serial = peer.sign_serial.wrapping_add(1);
                            peer.sign_edit = Some(SignRequest { cell, front, sent: false });
                        }
                        Request::Open(Used::Lectern { cell }) => {
                            peer.book_open.0 = None;
                            peer.lectern.open(cell, &self.world);
                        }
                        Request::Open(Used::OpenBook { slot }) => {
                            peer.lectern = Default::default();
                            peer.inventory.prefer_book(slot);
                            peer.book_open = (Some(slot), peer.book_open.1.wrapping_add(1));
                        }
                        Request::Open(Used::EditJigsaw { cell }) if self.game_master_now(&name) => {
                            let serial = peer.command_edit.as_ref().map_or(1, |(_, n)| n.wrapping_add(1));
                            if let Some(opened) = self.jigsaw_data(cell, serial) {
                                peer.structure_edit = None;
                                peer.jigsaw_edit = Some(opened.target);
                                peer.command_edit = Some((json!({"jigsaw": opened.to_json()}), serial));
                            }
                        }
                        // v1.5 Track 4: the guest opens the edit screen with
                        // the host's block entity or cart
                        // (`ClientboundBlockEntityDataPacket`).
                        Request::Open(Used::EditCommandBlock { cell }) if self.game_master_now(&name) => {
                            let target = super::command_block_edit::Edited::Block(cell);
                            if let Some(opened) = self.command_edit_data(target) {
                                let serial = peer.command_edit.as_ref().map_or(1, |(_, n)| n.wrapping_add(1));
                                peer.structure_edit = None;
                                peer.jigsaw_edit = None;
                                peer.command_edit = Some((opened.to_json(), serial));
                            }
                        }
                        Request::Open(Used::EditStructureBlock { cell }) if self.game_master_now(&name) => {
                            peer.jigsaw_edit = None;
                            if let Some((data, _)) = &mut peer.command_edit {
                                *data = Value::Null;
                            }
                            peer.structure_serial = peer.structure_serial.wrapping_add(1);
                            peer.structure_edit =
                                super::structure_block_edit::Request::new(self, cell, peer.structure_serial);
                        }
                        Request::Open(Used::Placed(voxelcraft::session::placement::Outcome::Placed {
                            cell,
                            block,
                            ..
                        })) if block.is_structure_block() => {
                            self.world.structure_author(cell, &name);
                        }
                        Request::Open(Used::EditCommandCart(id)) if self.game_master_now(&name) => {
                            let target = super::command_block_edit::Edited::Cart(id);
                            if let Some(opened) = self.command_edit_data(target) {
                                let serial = peer.command_edit.as_ref().map_or(1, |(_, n)| n.wrapping_add(1));
                                peer.structure_edit = None;
                                peer.jigsaw_edit = None;
                                peer.command_edit = Some((opened.to_json(), serial));
                            }
                        }
                        Request::Open(Used::Utility {
                            effect: crate::world::utilities::interact::Effect::EnderChest,
                            cell,
                        }) => {
                            self.peer_open(peer, Container::EnderChest(cell));
                        }
                        Request::Open(Used::Utility {
                            effect: crate::world::utilities::interact::Effect::AnchorSpawn,
                            ..
                        }) => self.tell_spawn_set(&PlayerRef::Agent(name.clone())),
                        // v1.2 Track 5 (BLD-05a): `sendChestLockedNotifications`'
                        // overlay message, on the guest's own screen (the
                        // world queued `block.chest.locked` for everyone).
                        Request::Open(Used::Locked { cell }) => {
                            peer.overlay = Some(format!("{} is locked!", super::hud::locked_name(&self.world, cell)));
                        }
                        Request::Open(_) => {}
                        Request::MagicDamage(amount) => {
                            if let Some(bot) = self.agents.players.get_mut(&name) {
                                bot.agent.hurt_magic(amount, &mut self.mobs.entities);
                            }
                        }
                    }
                }
                if let Some(p) = used {
                    match self.world.get_block(p) {
                        Some(b) if b.is_bed() || super::bed::is_straw(Some(b)) => {
                            if let Some(message) = self.agent_use_bed(&name, p).1 {
                                peer.overlay = Some(message);
                            }
                        }
                        Some(Block::CRAFTING_TABLE) => {
                            self.peer_open(peer, Container::CraftingTable(Some(p)));
                        }
                        Some(b) if crate::world::chest::is_chest(b) => {
                            self.peer_open(peer, Container::Chest(p));
                        }
                        Some(b) if crate::world::furnace::is_furnace(b) => {
                            self.peer_open(peer, Container::Furnace(p));
                        }
                        Some(b) if b.is_brewing_stand() => {
                            self.peer_open(peer, Container::Brewing(p));
                        }
                        Some(Block::ENCHANTING_TABLE) => {
                            self.peer_open(peer, Container::Enchanting(p));
                        }
                        Some(b) if b.is_anvil() => {
                            self.peer_open(peer, Container::Anvil(p));
                        }
                        Some(b) if b.base() == Block::GRINDSTONE => {
                            self.peer_open(peer, Container::Grindstone(p));
                        }
                        Some(Block::SMITHING_TABLE) => {
                            self.peer_open(peer, Container::Smithing(p));
                        }
                        Some(b) if b.base() == Block::STONECUTTER => {
                            self.peer_open(peer, Container::Stonecutter(p));
                        }
                        Some(b) if b.base() == Block::LOOM => {
                            self.peer_open(peer, Container::Loom(p));
                        }
                        Some(b) if b.base() == Block::CARTOGRAPHY_TABLE => {
                            self.peer_open(peer, Container::Cartography(p));
                        }
                        Some(crate::world::beacon::BEACON) => {
                            self.peer_open(peer, Container::Beacon(p));
                            if let Some(bot) = self.agents.players.get_mut(&name) {
                                super::beacon::init_choice(&mut bot.agent.session, &self.world, p);
                            }
                        }
                        _ => {}
                    }
                }
            }
            // v1.10 Track 1: a guest goes through portals itself
            // ([`Game::guest_portals`]).
            if peer.open
                || peer.sign_edit.is_some()
                || self.agents.players[&name].agent.session.vitals.is_dead()
                || self.agents.players[&name].agent.session.sleeping.is_some()
            {
                self.agent_hands(&name, &mut peer.body, |h| {
                    h.attack_button(false, false);
                    h.use_button(false);
                });
                peer.previous_buttons = input.buttons;
            } else {
                peer.previous_buttons = input.buttons;
            }
            peer.edges.clear();
            peer.applied = input.sequence;
        }
        self.lan.peers = peers;
        if !self.command_outputs.is_empty() {
            self.apply_command_outputs();
        }
    }
    /// Each guest's snapshot of the level it plays in: the host's, then
    /// (v1.10 Track 1) each other level with guests, swapped in.
    pub(super) fn send_lan_state(&mut self) {
        // v1.10 Track 1: a guest that left its level is sent its
        // destination's `Welcome` at once (Java's `ClientboundRespawnPacket`):
        // its client waits there, sending input but predicting nothing, so
        // the trip and the End credits it watches meanwhile don't count as
        // a lost connection. Its menu closes first, its items returned.
        for trip in &mut self.player_trips {
            if let Some(peer) = self.lan.peers.iter_mut().find(|p| p.profile.as_deref() == Some(trip.name.as_str()))
                && (trip.needs_welcome || peer.dimension != trip.to)
            {
                welcome_peer(peer, &mut trip.bot, &self.world.generator, trip.to);
                trip.needs_welcome = false;
            }
        }
        self.send_player_lists();
        self.tick_latency();
        self.send_lan_state_here();
        for i in 0..self.levels.len() {
            if self.levels[i].attended() {
                self.with_level(i, |g| g.send_lan_state_here());
            } else {
                let l = &mut self.levels[i];
                l.tap = None;
                l.effects.clear();
                l.horns.clear();
            }
        }
    }

    /// The snapshots of the guests in the level swapped in.
    fn send_lan_state_here(&mut self) {
        if self.lan.peers.is_empty() {
            self.audio.tap = None;
            self.lan.effects.clear();
            self.lan.horns.clear();
            return;
        }
        // v1.0 gap Track 8e: a host watching the credits has left the level
        // (`ServerPlayer.showEndCredits`), so guests don't see them. v1.10
        // Track 1: nor do guests in another level.
        let host_here = self.host_present();
        // v1.0 R17c: each player's outer layers and main arm go along
        // (Java's player entity data, `DATA_PLAYER_MODE_CUSTOMISATION` and
        // `DATA_PLAYER_MAIN_HAND`).
        let look = |mut v: Value, (parts, left): (ModelParts, bool)| {
            v["parts"] = json!(parts.0);
            v["lh"] = json!(left);
            v
        };
        let host_look = (self.settings.model_parts, self.settings.left_handed);
        let players: Vec<_> = std::iter::once(look(
            player_row(
                &self.session,
                self.body.actions.selected,
                &self.lan.profile,
                self.hand.swing_time(),
                self.hand.off_swing_time(),
                self.session.using(self.body.actions.selected),
            ),
            host_look,
        ))
        .filter(|_| host_here)
        .chain(self.agents.players.iter().filter(|(_, b)| b.active).map(|(n, b)| {
            look(
                state_lite(
                    &b.agent,
                    n,
                    b.hand.swing_time(),
                    b.hand.off_swing_time(),
                    b.agent.session.using(b.agent.selected),
                ),
                b.look,
            )
        }))
        .collect();
        // Once a tick, with the host's level.
        if !self.unattended {
            self.lan.look_ticks = self.lan.look_ticks.wrapping_add(1);
            self.lan.stats_ticks += 1;
        }
        if self.lan.stats_ticks >= 200 {
            // Every ten seconds: tick cost and bandwidth, for docs/lan.md's measurements.
            let sent: u64 = self.lan.peers.iter().map(|p| p.connection.sent_bytes).sum();
            let rate = sent.saturating_sub(self.lan.stats_sent) as f64 / 10.0 / 1024.0;
            log::info!(
                "LAN stats: {} clients, tick {:.2} ms avg / {:.2} ms max, {:.1} KiB/s sent ({:.1} per client)",
                self.lan.peers.len(),
                self.lan.stats_tick_secs * 1000.0 / self.lan.stats_ticks as f64,
                self.lan.stats_tick_max * 1000.0,
                rate,
                rate / self.lan.peers.len().max(1) as f64,
            );
            self.lan.stats_ticks = 0;
            self.lan.stats_tick_secs = 0.0;
            self.lan.stats_tick_max = 0.0;
            self.lan.stats_sent = sent;
        }
        // Sounds and particles since the last state, replayed by clients near them.
        let mut sounds = self.audio.tap.replace(Vec::new()).unwrap_or_default();
        // v1.10 Track 1: positionless sounds are the host's own, heard only
        // in the host's level.
        if !self.host_here() {
            sounds.retain(|t| t.1.is_some());
        }
        let horns = std::mem::take(&mut self.lan.horns);
        let effects = std::mem::take(&mut self.lan.effects);
        let host_pos = self.session.player.pos;
        let breaking = self.all_breaking();
        // R18: the entities' sound instances, sent to the clients near them.
        let world_loops = self.lan_world_instances();
        let host_view = self.settings.render_distance.clamp(2, LAN_VIEW_MAX);
        let widest = self.lan.peers.iter().map(|p| p.view.min(host_view)).max().unwrap_or(2);
        self.world.set_agent_radius(widest + 2);
        // v1.5 Track 2: the scoreboard's displays and teams, for the guests
        // whose copy is behind.
        // v1.7 Track 5: `/fillbiome`'s cells, written once for the guests
        // whose copy is behind (`None` when too many for a snapshot).
        let biomes_key = (self.world.biome_edits.revision(), self.dimension);
        let mut biome_edits: Option<Option<String>> = None;
        let scoreboard_revision = self.scoreboard.revision;
        let scoreboard = self
            .lan
            .peers
            .iter()
            .any(|p| p.scoreboard_sent != Some(scoreboard_revision))
            .then(|| self.scoreboard_json());
        // v1.6 Track 5: one too large for a snapshot goes in parts.
        let scoreboard_in_parts = scoreboard
            .as_ref()
            .is_some_and(|b| serde_json::to_vec(b).map_or(0, |v| v.len()) > scoreboard_parts::INLINE_BYTES);
        // v1.5 Track 6 (DEF-04): every player's skin (the host's own, each
        // guest's as sent; v1.6 Track 6: split-screen players' own).
        let skins: Vec<(String, PlayerSkin)> =
            std::iter::once((self.lan.profile.clone(), self.skins.local.skin.clone()))
                .filter(|_| host_here)
                .chain(
                    self.agents
                        .players
                        .iter()
                        .filter(|(_, b)| b.active)
                        .map(|(n, _)| (n.clone(), self.skin_of(Some(n)).clone())),
                )
                .collect();
        for peer in &mut self.lan.peers {
            let Some(profile) = peer.profile.clone() else {
                continue;
            };
            let name = &profile;
            for (player, skin) in skins.iter().filter(|(player, _)| player != name) {
                if peer.skins_sent.get(player) != Some(&skin.key()) && peer.connection.queued_bytes() <= 512 * 1024 {
                    peer.skins_sent.insert(player.clone(), skin.key());
                    let _ = peer.connection.send(Packet::Skin { player: player.clone(), bytes: skin.encode() });
                }
            }
            let Some(bot) = self.agents.players.get_mut(name) else {
                continue;
            };
            if peer.dimension != self.dimension {
                welcome_peer(peer, bot, &self.world.generator, self.dimension);
            }
            let Some(bot) = self.agents.players.get(name) else {
                continue;
            };
            // v1.7 Track 5 (DEF-03): the level's border as it changes (a
            // new level's starts as the default), and the tick rate.
            // A frozen game's `/tick step` moves a moving border on the host
            // only, so a frozen host resends it as its move advances.
            // (`Some` even at 0, so freezing alone sends it once more).
            let stepped = self.tick_rate.frozen().then(|| self.world.border.lerp_time());
            let border_key = (self.world.border.revision(), self.dimension, stepped);
            if peer.border_sent != Some(border_key) {
                peer.border_sent = Some(border_key);
                let _ = peer.connection.send(Packet::WorldBorder(self.world.border.sync()));
            }
            if peer.tick_sent != Some(self.tick_rate.revision()) {
                peer.tick_sent = Some(self.tick_rate.revision());
                let _ = peer.connection.send(Packet::TickState {
                    rate: self.tick_rate.rate(),
                    frozen: self.tick_rate.frozen(),
                    steps: self.tick_rate.steps_left(),
                });
            }
            let inventory = &bot.agent.session.inventory;
            if peer.connection.queued_bytes() <= 512 * 1024
                && let Some(page) = peer.lectern.next(&self.world, &bot.agent.session)
                && let Err(e) = peer.connection.send(page)
            {
                peer.connection.close(&e.to_string());
                continue;
            }
            if peer.connection.queued_bytes() <= 512 * 1024
                && let Some(part) = peer.inventory.next(inventory, bot.agent.grid)
                && let Err(e) = peer.connection.send(part)
            {
                peer.connection.close(&e.to_string());
                continue;
            }
            // v1.6 Track 5: the next part of a large scoreboard; the last
            // marks its revision sent.
            if peer.connection.queued_bytes() <= 512 * 1024
                && let Some((part, done)) = peer.scoreboard_parts.next()
            {
                if let Err(e) = peer.connection.send(part) {
                    peer.connection.close(&e.to_string());
                    continue;
                }
                if done.is_some() {
                    peer.scoreboard_sent = done;
                }
            }
            // v1.7 Track 1: the next part of the data packs' recipes and
            // advancements; after the last, the guest's recipe book and
            // progress go again, to be read over them.
            peer.pack_parts.update();
            if peer.connection.queued_bytes() <= 512 * 1024
                && let Some((part, done)) = peer.pack_parts.next()
            {
                if let Err(e) = peer.connection.send(part) {
                    peer.connection.close(&e.to_string());
                    continue;
                }
                if done {
                    peer.recipe_book_sent = None;
                    peer.advancements_sent = None;
                }
            }
            // v1.0 second gap round R7 (GEN-06): the images of the maps
            // the player carries and of framed maps within its view, as
            // Java's map data packets (changed colours only).
            if peer.connection.queued_bytes() <= 512 * 1024 {
                let pos = bot.agent.session.player.pos;
                let reach = f64::from(peer.view.min(host_view) * voxelcraft::world::chunk::CHUNK_SIZE_I);
                let mut ids: Vec<u32> = inventory
                    .slots
                    .iter()
                    .chain([&inventory.offhand, &inventory.cursor])
                    .flatten()
                    .filter_map(|s| s.map_id)
                    .collect();
                ids.extend(
                    voxelcraft::entity::decor::framed_maps(&self.mobs.entities.decor)
                        .into_iter()
                        .filter(|(_, cell, _)| (cell.as_dvec3() - pos).with_y(0.0).length() <= reach)
                        .map(|(id, _, _)| id),
                );
                ids.sort_unstable();
                ids.dedup();
                peer.maps.retain(|id| ids.binary_search(&id).is_ok());
                for id in ids {
                    if let Some(map) = self.world.maps.maps.get(&id)
                        && let Some(packet) = peer.maps.update(id, map)
                    {
                        let _ = peer.connection.send(Packet::Map(Box::new(packet)));
                    }
                }
            }
            let view = peer.view.min(host_view);
            let center = chunk_of(bot.agent.session.player.pos.floor().as_ivec3());
            // Two rings beyond the client's view, so every meshed chunk has all eight
            // horizontal neighbours (diagonals of edge chunks reach about r + 1.42).
            let radius = view + 2;
            let chunks = self.world.network_chunks(center, radius);
            peer.sent.retain(|p, _| {
                let d = (IVec3::new(p.0, p.1, p.2) - center).with_y(0);
                d.length_squared() <= radius * radius
            });
            // Changed chunks the client has go first as cell edits (a whole chunk only past
            // MAX_EDITS changes); then up to 32 new chunks, nearest first.
            let mut fresh = 0;
            for (pos, data) in chunks {
                let key = (pos.x, pos.y, pos.z);
                let old = peer.sent.get(&key);
                if old.is_some_and(|old| Arc::ptr_eq(old, &data)) {
                    continue;
                }
                if peer.connection.queued_bytes() > 512 * 1024 {
                    break;
                }
                let edits = old
                    .and_then(|old| voxelcraft::world::chunk::ChunkData::diff(old, &data, voxelcraft::lan::MAX_EDITS));
                let packet = match edits {
                    Some(cells) => Packet::Edits { pos, cells },
                    None if fresh < 32 => {
                        fresh += 1;
                        Packet::Chunk { pos, data: data.clone() }
                    }
                    None => continue,
                };
                if peer.connection.send(packet).is_ok() {
                    peer.sent.insert(key, data);
                }
            }
            let work: Vec<_> = bot.agent.session.work.iter().map(|s| stack_to_string(*s)).collect();
            let container = match peer.body.container() {
                Container::Chest(p) => {
                    // A double chest's other half (protocol 3 clients without it see one half).
                    let partner = self.world.chest_partner(p);
                    let partner_state = partner.and_then(|q| self.world.chest(q)).map(|c| c.serialize());
                    // v0.17 Track C1: a crafter's disabled slots, as a bit mask.
                    let disabled = self.world.crafter(p).map(|c| c.disabled);
                    let mut chest = json!({"kind":"chest","pos":p.to_array(),"state":self.world.chest(p).map(|c|c.serialize()),
                        "partner":partner.map(|q|q.to_array()),"partner_state":partner_state,
                        "crafter_disabled":disabled});
                    // v1.9 Track 6: `JukeboxMenu`'s data slot, the playlist
                    // position of a jukebox under the chest (older guests
                    // ignore it).
                    let below = p - glam::IVec3::Y;
                    if self.world.get_block(below).is_some_and(voxelcraft::world::jukebox::is_jukebox) {
                        chest["jukebox_playlist"] = json!(self.world.jukebox(below).and_then(|j| j.playlist));
                    }
                    chest
                }
                Container::EnderChest(p) => json!({"kind":"ender_chest","pos":p.to_array()}),
                Container::Furnace(p) => {
                    json!({"kind":"furnace","pos":p.to_array(),"state":self.world.furnace(p).map(|c|c.serialize())})
                }
                Container::Brewing(p) => {
                    json!({"kind":"brewing","pos":p.to_array(),"state":self.world.brewing_stand(p).map(|b|b.serialize())})
                }
                Container::Enchanting(p) => json!({"kind":"enchanting","pos":p.to_array(),"work":work}),
                Container::Anvil(p) => json!({"kind":"anvil","pos":p.to_array(),"work":work}),
                Container::Grindstone(p) => json!({"kind":"grindstone","pos":p.to_array(),"work":work}),
                Container::Smithing(p) => json!({"kind":"smithing","pos":p.to_array(),"work":work}),
                Container::Stonecutter(p) | Container::Loom(p) | Container::Cartography(p) => {
                    let kind = match peer.body.container() {
                        Container::Stonecutter(_) => "stonecutter",
                        Container::Loom(_) => "loom",
                        _ => "cartography",
                    };
                    let s = &bot.agent.session;
                    let input = s.work_input.map(|i| i.0);
                    json!({"kind":kind,"pos":p.to_array(),"work":work,"choice":s.work_choice,"input":input})
                }
                // v0.16 Track C: the beacon's payment, chosen powers and levels.
                Container::Beacon(p) => {
                    let levels = self.world.beacon(p).map_or(0, |b| b.levels);
                    json!({"kind":"beacon","pos":p.to_array(),"work":work,"choice":bot.agent.session.work_choice,
                        "levels":levels})
                }
                Container::Trading(id) => match self.mobs.entities.merchant(id) {
                    // v1.0 R17c: with the guest's prices, payment slots and
                    // selected offer (`MerchantMenu`).
                    Some(m) => json!({"kind":"trading","uid":m.uid,"trade":m.trade_view_for(bot.agent.session.id),
                        "work":work,"choice":bot.agent.session.work_choice}),
                    None => json!({"kind":"inventory"}),
                },
                Container::Minecart(id) => {
                    let slots: Vec<_> = self
                        .mobs
                        .entities
                        .vehicle_slots(id)
                        .map(|s| s.iter().map(|s| stack_to_string(*s)).collect())
                        .unwrap_or_default();
                    let mount = self.mobs.entities.mount(id).and_then(|m| m.mount.as_ref());
                    json!({"kind":"vehicle","id":id,"slots":slots,"chest":mount.is_some_and(|s| s.chest),
                        "strength":mount.map_or(3, |s| s.strength)})
                }
                // v1.13 Track 4.
                Container::Mod(id) => peer.menu_json(bot.agent.session.mod_menu_as(id)),
                Container::CraftingTable(_) => json!({"kind":"crafting"}),
                Container::Inventory => json!({"kind":"inventory"}),
            };
            let refresh = self.lan.look_ticks.is_multiple_of(20);
            let mut looked = BTreeMap::new();
            let mobs: Vec<_> = self
                .mobs
                .entities
                .mobs
                .iter()
                .filter(|m| m.pos.distance_squared(bot.agent.session.player.pos) < 160.0 * 160.0)
                .take(MAX_MOBS)
                .map(|m| {
                    // Compact pose: uid, kind, position, yaws/pitch, health,
                    // hurt, dying (-1 alive), size, baby, animation clock.
                    let kind = m.kind.lan_index();
                    let mut v = json!({"m":[m.uid, kind, r3(m.pos.x), r3(m.pos.y), r3(m.pos.z), r3(m.pose_values()[0] as f64),
                        r3(m.head_yaw as f64), r3(m.head_pitch as f64), r3(m.health as f64), r3(m.hurt as f64),
                        m.dying.map_or(-1.0, |d| r3(d as f64)), m.size, u8::from(m.is_baby()), m.tick_count]});
                    m.write_lan_look(&mut v, refresh || peer.looked.get(&m.uid) != Some(&m.kind));
                    // Observed movement can't tell a new guest where in its
                    // stride a mob is, or convey the kick when it gets hit.
                    if (v["look"].is_object() || m.hurt > 0.0) && (m.limb_phase != 0.0 || m.limb_amp != 0.0) {
                        v["walk"] = json!([m.limb_phase, m.limb_amp]);
                    }
                    // v0.17 Track D1: the vehicle a mob sits in, so a guest
                    // keeps the cart-passenger link.
                    if let Some(vehicle) = m.riding {
                        v["r"] = json!(vehicle);
                    }
                    if m.anim.tail_counter > 0 {
                        v["tail"] = json!(m.anim.tail_counter);
                    }
                    // v1.10 Track 3: an iron golem's `offerFlowerTick`, which
                    // counts down every tick (Java's entity events 11 and 34).
                    let flower = m.offer_flower_tick();
                    if flower > 0 {
                        v["flower"] = json!(flower);
                    }
                    // v1.0 gap Track 7c: the squid's tentacle cycle and the
                    // bee's `shouldRoll` drive their client animations
                    // every tick, so they ride with the pose too.
                    if let Some(t) = m.tentacle_cycle() {
                        v["tc"] = json!(r3(t as f64));
                    }
                    if m.bee.is_some_and(|b| b.rolling) {
                        v["roll"] = json!(true);
                    }
                    // v1.0 gap Track 8d: a burning mob carries Java's flame.
                    if m.burning {
                        v["fire"] = json!(true);
                    }
                    // v1.0 gap Track 7f: the villager's `unhappyCounter`
                    // (synched data in Java) drives its head shake.
                    if let Some(c) = m.villager.as_ref().map(|v| v.unhappy).filter(|&c| c > 0) {
                        v["sad"] = json!(c);
                    }
                    // v1.3 Track 3 (UX-02): mob invisibility and an invisible
                    // illusioner's four decoy images.
                    if m.effects.has(voxelcraft::simulation::effects::Effect::Invisibility) {
                        v["invis"] = json!(true);
                        if m.kind == crate::entity::MobKind::Illusioner
                            && let Some(il) = m.illusion.as_deref()
                        {
                            let offs = |a: [DVec3; 4]| a.map(|o| [r3(o.x), r3(o.y), r3(o.z)]);
                            v["il"] = json!([il.ticks, offs(il.offsets[0]), offs(il.offsets[1])]);
                        }
                    }
                    looked.insert(m.uid, m.kind);
                    v
                })
                .collect();
            peer.looked = looked;
            let me = bot.agent.session.player.pos;
            let sounds = peer_sounds(&sounds, &horns, bot.agent.session.id, me, host_pos);
            // R18: the entities' sound instances near this player (bees,
            // guardians, sniffers, minecarts), which the client keeps playing.
            let loops = super::sound_instances::lan_loops(&world_loops, me);
            let effects: Vec<_> = effects
                .iter()
                .filter(|(p, _)| p.distance_squared(me) < 96.0 * 96.0)
                .take(128)
                .map(|(_, j)| j.clone())
                .collect();
            let cracks: Vec<_> = breaking
                .iter()
                .filter(|(p, _)| (p.as_dvec3() + 0.5).distance_squared(me) < 32.0 * 32.0)
                .take(crate::render::MAX_CRACKS)
                .map(|(p, f)| json!([p.x, p.y, p.z, r3(*f as f64)]))
                .collect();
            let extras = self.mobs.entities.replica_extras(bot.agent.session.player.pos, 160.0);
            let falling: Vec<_> = self
                .world
                .falling_blocks()
                .iter()
                .filter(|f| f.pos.distance_squared(bot.agent.session.player.pos) < 160.0 * 160.0)
                .take(256)
                .map(|f| f.replica())
                .collect();
            let carts: Vec<_> = self
                .mobs
                .entities
                .minecarts
                .iter()
                .filter(|c| c.pos.distance_squared(bot.agent.session.player.pos) < 160.0 * 160.0)
                .take(64)
                .map(|c| {
                    // v1.0 second gap round R15: a boat's bubble-column wobble.
                    let b = &c.boat;
                    // R11c: a led boat's rope end (`leash_pos`), which the
                    // client draws (its lead tick runs only here).
                    let mut row = json!({"cart": c.serialize_for_lan(), "paddle": c.paddle, "bubble": [b.bubble_angle_o, b.bubble_angle, b.eye_under], "rope": c.leash_pos.map(|p| p.to_array())});
                    // v1.14 Track 13: each paddle's stroke, and a hit's
                    // rocking. Track 19: a minecart's too, and its block.
                    c.write_boat_look(&mut row);
                    row
                })
                .collect();
            let items = self
                .mobs
                .entities
                .items
                .iter()
                .filter(|m| m.pos.distance_squared(bot.agent.session.player.pos) < 160.0 * 160.0)
                .take(256)
                .map(|m| m.serialize_for_lan())
                .collect::<Vec<_>>()
                .join(";");
            let arrows: Vec<_> = self
                .mobs
                .entities
                .arrows
                .iter()
                .filter(|a| a.pos.distance_squared(bot.agent.session.player.pos) < 160.0 * 160.0)
                .take(256)
                .map(|a| a.replica())
                .collect();
            let decor = self.mobs.entities.decor_near(bot.agent.session.player.pos, 160.0, 256);
            // Signs, shelves and chiseled bookshelves near the player, when
            // they changed or the player moved 16 blocks since the last send.
            let here = bot.agent.session.player.pos;
            let wood_version = self.world.wood_entities().version();
            let wood = match peer.wood_sent {
                Some((v, at)) if v == wood_version && at.distance_squared(here) < 16.0 * 16.0 => Value::Null,
                _ => json!(self.world.wood_near(here, 160.0, WOOD_BYTES)),
            };
            // `wood` is optional and distance/byte limited. The first
            // snapshot opening an editor must carry the actual side even
            // if a crowded scene sheds the nearby signs. Afterwards the
            // active serial alone keeps it open.
            let sign_edit = peer.sign_edit.and_then(|r| {
                if !self.world.editing_sign(bot.id, r.cell, r.front) {
                    return None;
                }
                if r.sent {
                    return Some(json!({"serial":peer.sign_serial}));
                }
                let (sign, entity) = self.world.sign_at(r.cell)?;
                let side = entity.side(r.front);
                Some(json!({"pos":r.cell.to_array(), "front":r.front, "serial":peer.sign_serial,
                    "block":sign.block().0, "color":side.color as u8, "lines":side.lines}))
            });
            // Everyone but this client itself (it has its own full state).
            let others: Vec<&Value> = players.iter().filter(|p| p["id"] != bot.id.0).collect();
            let mut snapshot = json!({"sequence":peer.applied,"self":state(&bot.agent,name),"players":others,"time":self.day_time,"end_clock":self.end_clock,"rain":self.weather.raining,"rain_strength":self.weather.strength,"thunder":self.weather.thundering,"dimension":self.dimension.name(),"seed":self.world.generator.seed,"view":view,"open":peer.open,"container":container,"grid_size":bot.agent.grid.size,"mobs":mobs,"carts":carts,"items":items,"decor":decor,"arrows":arrows,"extras":extras,"falling":falling,"sounds":sounds,"loops":loops,"effects":effects,"cracks":cracks,"wood":wood,"sign_edit":sign_edit});
            super::spectator::point_out(&mut snapshot, &bot.agent.session, &self.world, &self.mobs.entities);
            // The last snowball can already be gone when its use is
            // acknowledged. The off-hand still waits for a fresh press.
            if peer.body.main_used {
                snapshot["self"]["main_used"] = true.into();
            }
            // Built-in cooldowns are separate from stacks' use_cooldown
            // groups. A guest needs both to know which hand gets the use.
            let v = &bot.agent.session.vitals;
            let shield = bot.agent.session.shield_cooldown();
            if v.pearl_cooldown > 0.
                || v.wind_charge_cooldown > 0.
                || v.chorus_cooldown > 0.
                || v.horn_cooldown > 0.
                || shield > 0
            {
                snapshot["self"]["use_cooldowns"] = json!({
                    "pearl": v.pearl_cooldown, "wind": v.wind_charge_cooldown, "chorus": v.chorus_cooldown,
                    "horn": v.horn_cooldown, "shield": shield
                });
            }
            snapshot["day_count"] = json!(self.day_count);
            snapshot["thunder_strength"] = json!(self.weather.thunder);
            snapshot["copper_golem_statues"] = json!(self.world.copper_golem_statues_near(here));
            // v1.5 Track 4: a command block edit screen to open (a wire
            // addition; the protocol number is the integrator's).
            if let Some((data, serial)) = peer.command_edit.as_ref().filter(|(d, _)| !d.is_null()) {
                snapshot["command_edit"] = json!({"serial": serial, "data": data});
            }
            let viewer = &bot.agent.session;
            if peer.structure_edit.as_ref().is_some_and(|r| !r.valid(viewer, &self.world, self.dimension)) {
                peer.structure_edit = None;
            }
            if let Some(data) = peer.structure_edit.as_ref().and_then(|request| request.pending.as_ref()) {
                snapshot["structure_edit"] = data.clone();
            }
            if viewer.can_use_game_master_blocks() || viewer.mode == GameMode::Spectator {
                snapshot["structure_boxes"] = self.world.structure_boxes_json(viewer.player.eye());
            }
            // v1.6 Track 6: whether the guest is an operator, for its
            // Operator Utilities tab (a wire addition).
            snapshot["operator"] = json!(bot.agent.session.operator);
            // v1.1 Track 5: block entities' names near the player, for the
            // screens it opens (the host checks locks).
            snapshot["kept"] = json!(self.world.kept_near(here, 16.0));
            snapshot["workstations"] = json!(self.world.banners_near(here, 160.0));
            // v0.16 Track B: shulker box lids that are open or moving.
            snapshot["shulker_lids"] = json!(self.world.shulker_lids_near(here, 160.0));
            // v0.18 Track 9: chest lids and barrel tops in use or moving.
            snapshot["lids"] = json!(self.world.lids_near(here, 160.0));
            // R15c (AUT-02): blocks pistons are moving, for the guest to
            // draw and collide with.
            snapshot["moving_pistons"] = self.world.moving_pistons_near(here, 160.0);
            // v1.0 final F6: the raid bar this guest's player is on, as
            // `ServerBossEvent.addPlayer` shows it to each raid player.
            snapshot["raid_bar"] = raid_bar_json(self.mobs.entities.raids.bar_for(bot.agent.session.id));
            // v1.5 Track 3: the `/bossbar` bars this guest is on. An
            // added key: older guests ignore it.
            snapshot["boss_bars"] = Value::Array(self.boss_bars.shown_to(name).iter().map(|b| b.to_json()).collect());
            // v1.0 R17c: a Hardcore world, for the guest's own Game Over
            // screen and hearts (`LevelData.isHardcore`).
            snapshot["hardcore"] = json!(self.hardcore);
            // `ClientboundSetDefaultSpawnPositionPacket`: where the guest's
            // compass points. Its own world is another's until it joins.
            snapshot["world_spawn"] = json!(self.world_spawn.to_array());
            if self.world_spawn_dimension != Dimension::Overworld {
                snapshot["world_spawn_dimension"] = json!(self.world_spawn_dimension.name());
            }
            // v1.0 final Track F4: brushed finds rising out of their blocks.
            snapshot["emerging"] = json!(self.world.emerging_near(here, crate::render::signs::RANGE));
            // v1.0 final track F3: bells shaking after a ring.
            snapshot["bells"] = json!(self.world.bells_near(here, 160.0));
            // v1.3 Track 3 (BLD-05b): decorated pots wobbling after use.
            let pot_wobbles = self.world.pot_wobbles_near(here, 160.0);
            if !pot_wobbles.is_empty() {
                snapshot["pot_wobbles"] = json!(pot_wobbles);
            } else {
                snapshot["pot_wobbles"] = json!([]);
            }
            if let (Some(slot), serial) = peer.book_open
                && peer.inventory.held_matches(slot, inventory)
            {
                snapshot["book_open"] = json!({ "serial": serial, "slot": slot });
            }
            // v0.18 Track 5: the guest's recipe book when it changed, and the
            // rule that hides the result of recipes it doesn't know.
            let book_revision = bot.agent.session.recipe_book.revision;
            let packs_current = peer.pack_parts.current();
            if packs_current && peer.recipe_book_sent != Some(book_revision) {
                snapshot["recipe_book"] = json!(bot.agent.session.recipe_book.serialize());
            }
            // v1.4 Track 3: the guest's advancement progress, when it changed.
            let advancements_revision = bot.agent.session.advancements.revision;
            if packs_current && peer.advancements_sent != Some(advancements_revision) {
                snapshot["advancements"] = json!(bot.agent.session.advancements.serialize());
            }
            if peer.statistics_wanted {
                snapshot["statistics"] = json!(bot.agent.session.stats.serialize());
            }
            if peer.scoreboard_sent != Some(scoreboard_revision)
                && let Some(board) = &scoreboard
            {
                if scoreboard_in_parts {
                    peer.scoreboard_parts.start(scoreboard_revision, board);
                } else if !peer.scoreboard_parts.sending() {
                    snapshot["scoreboard"] = board.clone();
                }
            }
            snapshot["limited_crafting"] = json!(self.gamerules.bool("limited_crafting"));
            // v1.10 Track 6 (PLY-03d): the guest's F3 screen follows the
            // host's rule (Java's login packet and entity events 22 and 23).
            snapshot["reduced_debug_info"] = json!(self.gamerules.bool("reduced_debug_info"));
            // v1.2 Track 5 (BLD-05b): the sides of decorated pots near the
            // player, when they changed (Java's pot update tag).
            let pots = self.world.pots_near(here, 160.0);
            if peer.pots_sent.as_ref() != Some(&pots) {
                snapshot["pots"] = json!(pots);
            }
            // The food on the campfires near the player and the mobs in the
            // spawners, when they change (their block entities' update tags).
            let fires = self.world.campfires_near(here, 160.0);
            if peer.fires_sent.as_ref() != Some(&fires) {
                snapshot["campfires"] = fires;
            }
            let (cages, cages_key) = self.world.cages_near(here, 160.0);
            if peer.cages_sent.as_ref() != Some(&cages_key) {
                snapshot["cages"] = cages;
            }
            // v1.7 Track 5: `/fillbiome`'s cells as they change
            // (`resendBiomesForChunks`); too many for a snapshot stay the
            // host's alone.
            if peer.biomes_sent != Some(biomes_key) {
                let text = biome_edits.get_or_insert_with(|| {
                    let text = self.world.biome_edits.save().unwrap_or_default();
                    (text.len() <= MAX_BIOME_EDIT_BYTES).then_some(text)
                });
                match text {
                    Some(text) => snapshot["biome_edits"] = json!(text),
                    None => peer.biomes_sent = Some(biomes_key),
                }
            }
            // v1.2 Track 5 (BLD-05a): an overlay message, once.
            if let Some(text) = peer.overlay.take() {
                snapshot["overlay"] = json!(text);
            }
            if let Some((_, sound)) = peer.elder_curse {
                snapshot["elder_curse"] = json!(sound);
            }
            if !peer.shown.is_empty() {
                snapshot["shown"] = Value::Array(std::mem::take(&mut peer.shown));
            }
            let (snapshot, shed_looks) = match peer.body.container() {
                Container::EnderChest(_) => fit_chests(snapshot, &[("state", &bot.agent.session.ender)]),
                Container::Chest(p) => {
                    let partner = self.world.chest_partner(p).and_then(|q| self.world.chest(q));
                    let chests = [("state", self.world.chest(p)), ("partner_state", partner)];
                    let chests: Vec<_> = chests.into_iter().filter_map(|(key, c)| Some((key, c?))).collect();
                    if chests.iter().any(|(_, c)| long_chest(c)) {
                        fit_chests(snapshot, &chests)
                    } else {
                        fit_state(snapshot)
                    }
                }
                _ => fit_state(snapshot),
            };
            if snapshot.as_ref().is_some_and(|v| v["wood"].is_string()) {
                peer.wood_sent = Some((wood_version, here));
            }
            if let Some(edit) = &mut peer.sign_edit
                && snapshot.as_ref().is_some_and(|v| v["sign_edit"].is_object())
            {
                edit.sent = true;
            }
            if snapshot.as_ref().is_some_and(|v| v["recipe_book"].is_string()) {
                peer.recipe_book_sent = Some(book_revision);
            }
            if snapshot.as_ref().is_some_and(|v| v["advancements"].is_string()) {
                peer.advancements_sent = Some(advancements_revision);
            }
            if snapshot.as_ref().is_some_and(|v| v["statistics"].is_string()) {
                peer.statistics_wanted = false;
            }
            if snapshot.as_ref().is_some_and(|v| v["scoreboard"].is_object()) {
                peer.scoreboard_sent = Some(scoreboard_revision);
            }
            // v1.5: the edit screen's data goes once; the serial stays for the
            // next screen.
            if snapshot.as_ref().is_some_and(|v| v["command_edit"].is_object())
                && let Some((data, _)) = &mut peer.command_edit
            {
                *data = Value::Null;
            }
            if snapshot.as_ref().is_some_and(|v| v["structure_edit"].is_object())
                && let Some(request) = &mut peer.structure_edit
            {
                request.pending = None;
            }
            if let Some(text) = snapshot.as_ref().and_then(|v| v["pots"].as_str()) {
                peer.pots_sent = Some(text.to_owned());
            }
            if let Some(fires) = snapshot.as_ref().map(|v| &v["campfires"]).filter(|v| v.is_array()) {
                peer.fires_sent = Some(fires.clone());
            }
            if snapshot.as_ref().is_some_and(|v| v["cages"].is_object()) {
                peer.cages_sent = Some(cages_key);
            }
            if snapshot.as_ref().is_some_and(|v| v["biome_edits"].is_string()) {
                peer.biomes_sent = Some(biomes_key);
            }
            if shed_looks {
                // Looks dropped to fit: resend them all next tick.
                peer.looked.clear();
            }
            let result = match snapshot {
                Some(v) => {
                    peer.elder_curse = None;
                    peer.connection.send(Packet::State(v))
                }
                None => Ok(()),
            };
            if let Err(e) = result.and_then(|()| peer.connection.flush()) {
                peer.connection.close(&e.to_string());
            }
        }
    }
    fn reset_lan_world(&mut self, generator: Generator) {
        if let Some(renderer) = self.renderer.get_mut() {
            renderer.clear_world();
        }
        // There can be many ticks between the Welcome and the first
        // snapshot. Finish actions while the old entities are available.
        self.session.reset_camera();
        self.session.end_level_actions(&mut self.mobs.entities);
        self.session.player.solid_entities.clear();
        self.body.actions.reset();
        self.set_lan_inventory_open(false);
        // Match the host's forget_menu without returning any of its
        // inventory slots locally. The host settles those on departure.
        self.body.container = Container::Inventory;
        self.session.show_lan_menu(None);
        self.lan.sign_serial = None;
        // Stop playback in the old level while it still owns the listener.
        self.audio.stop_records();
        self.audio.stop(None, None);
        self.agents.players.clear();
        self.lan.remote_cracks.clear();
        self.lan.raid_bar = None;

        // Maps are game-wide. The host sends only changed rectangles after
        // the first image, including while the holder changes levels.
        let maps = self.lan.welcomed.then(|| std::mem::take(&mut self.world.maps));
        let seed = generator.seed;
        self.dimension = generator.dimension;
        self.arrival = None;
        self.view.arrive();
        self.world = World::new_remote(Arc::new(generator), self.settings.render_distance);
        self.sync_listeners();
        self.sound_instances.clear();
        self.audio.stop_instances();
        self.elytra_sound.interrupt();
        self.lan.predictions.clear();
        self.lan.predicted_eating = None;
        self.lan.predicted_hold = None;
        self.lan.predicted_main_used = false;
        self.lan.predicted_bundle = None;
        self.lan.predicted_horn = None;
        self.lan.predicted_draw = None;
        self.lan.use_pressed = false;
        self.lan.lectern = None;
        self.lan.ready = false;
        if let Some(maps) = maps {
            self.world.maps = maps;
        }
        // A fresh system drops pending particle sounds and the old
        // biome cache as well as the visible particles and emitters.
        self.particles = crate::particles::System::new(seed);
        self.session.player.enter_level();
        self.mobs.entities = crate::entity::Entities::new(seed);
        self.mobs.entities.dimension = self.dimension;
    }

    fn set_lan_inventory_open(&mut self, open: bool) {
        if self.inventory_open != open {
            self.inventory_open = open;
            self.mouse_after_screen();
            self.body.left_held = false;
            self.body.right_held = false;
            self.keys.clear();
        }
    }

    fn sample_lan_input(&mut self) -> Input {
        let movement = self.movement_input(false);
        let active = !self.menu.is_open() && !self.console.open && !self.inventory_open && self.mouse_grabbed;
        self.lan.sequence = self.lan.sequence.wrapping_add(1);
        Input {
            sequence: self.lan.sequence,
            yaw: self.session.player.yaw,
            pitch: self.session.player.pitch,
            forward: movement.forward as f32,
            right: movement.right as f32,
            buttons: u8::from(movement.jump)
                | (u8::from(movement.descend) * 2)
                | (u8::from(movement.sprint) * 4)
                | (u8::from(active && self.body.left_held) * 8)
                | (u8::from(active && self.body.right_held) * 16)
                | (u8::from(self.session.player.flying) * 32),
            selected: self.body.actions.selected as u8,
        }
    }

    /// Send the hand and aim at the click, before predicting the hotbar
    /// selection that subsequent inputs will carry. Only the host swaps
    /// stacks or creates a new one.
    pub(super) fn lan_pick_block(&mut self) {
        let input = self.sample_lan_input();
        self.lan_send(Packet::Input(input));
        self.lan_command("pick");
        if let Some(i) = self.session.pick_hotbar_slot(usize::from(input.selected), &self.world) {
            self.select(i);
        }
    }

    pub(super) fn lan_button_edge(&mut self, attack: bool, pressed: bool) {
        if !attack && pressed {
            // The host sees every press; remember one between client ticks.
            self.lan.use_pressed = true;
        }
        let input = self.sample_lan_input();
        self.lan_send(Packet::Input(input));
        self.lan_command(match (attack, pressed) {
            (true, true) => "attack_down",
            (true, false) => "attack_up",
            (false, true) => "use_down",
            (false, false) => "use_up",
        });
    }
    /// The movement a LAN client predicts for one of its inputs: the host
    /// blocks sprinting by hunger and blindness. The guest predicts the
    /// slow-down for a meal, draw, bundle or horn without running the
    /// host's consumption clock (Java's `isUsingItem`).
    fn lan_movement(&self, input: &Input, use_state: LanUse) -> voxelcraft::player::MoveInput {
        voxelcraft::player::MoveInput {
            sprint_blocked: !self.session.vitals.may_sprint(self.session.mode.invulnerable()),
            using_item: input.buttons & 16 != 0
                && (use_state.eating || use_state.drawing || use_state.other_slow || use_state.bundle || use_state.horn),
            ..input.movement()
        }
    }

    pub(super) fn tick_lan_client(&mut self) {
        // v1.7 Track 5: the host's tick state counts down its steps here
        // too, and the border moves on while the game runs
        // (`ClientLevel.tick`). While the host is frozen its `/tick step`s
        // arrive as border snapshots, so the guest doesn't move it too.
        self.tick_rate.tick();
        if !self.tick_rate.frozen() {
            self.world.border.tick();
        }
        // As the host's tick does: a frozen game's `/tick step`s run it too.
        self.update_weathering(self.tick_rate.runs_normally());
        // v1.14 Track 4: the view darkens and clears between snapshots too.
        self.session.tick_sleep();
        // R18: the host's sound instances from its last snapshot; v1.2
        // Track 5 (FOO-04b, UX-02): with this player's own riding and
        // gliding loops, which Java's client starts itself.
        if self.lan.ready {
            let mut loops = self.sound_instances.clone();
            self.player_sound_instances(&mut loops);
            self.audio.tick_instances(&mut loops);
        }
        let mut input = self.sample_lan_input();
        // v1.0 Track 9: the host simulates this player, so an auto-jump the
        // client's own move found goes to it as a jump press.
        self.session.player.auto_jump = self.settings.auto_jump;
        self.session.player.sprint_window = self.settings.sprint_window;
        if self.session.player.take_auto_jump() {
            input.buttons |= 1;
        }
        let slot = usize::from(input.selected).min(8);
        self.session.sync_gear(slot);
        let use_held = input.buttons & 16 != 0;
        let drawable = self
            .session
            .inventory
            .get(slot)
            .is_some_and(|s| matches!(s.item, Item::BOW | Item::CROSSBOW | voxelcraft::weapons::TRIDENT));
        // The host starts a draw on the press of use (`Hands::use_button`),
        // then keeps it while use stays held on the same weapon.
        // A press since the last tick means use was released first, which
        // ends any draw; the press then starts a new one only if it can.
        let repressed = self.lan.use_pressed;
        let pressed = use_held && (!self.lan.use_was_held || repressed);
        if use_held != self.lan.use_was_held || repressed {
            self.lan.use_edge_sequence = input.sequence;
        }
        self.lan.use_was_held = use_held;
        self.lan.use_pressed = false;
        let use_state = if self.lan.ready {
            self.lan.predicted_draw = match self.lan.predicted_draw {
                Some(drawn) if use_held && !repressed && drawn == slot && drawable => Some(drawn),
                _ if pressed && drawable && self.session.can_draw(slot, &self.world) => Some(slot),
                _ => None,
            };
            self.lan.sample_use(&self.session, &self.world, &input, pressed)
        } else {
            LanUse::default()
        };
        let movement = self.lan_movement(&input, use_state);
        self.lan_send(Packet::Input(input));
        // v1.0 R17c: Skin Customization and Main Hand go to the host when
        // they change (Java's `broadcastOptions`).
        let look = (self.settings.model_parts, self.settings.left_handed);
        if self.lan.sent_look != Some(look) {
            self.lan.sent_look = Some(look);
            self.lan_command(&client_info(look));
        }
        // v1.5 Track 6 (DEF-04): and the skin, when it changes.
        self.skins.local.refresh(&self.settings);
        let skin = &self.skins.local.skin;
        if self.lan.sent_skin != Some(skin.key()) {
            self.lan.sent_skin = Some(skin.key());
            self.lan_send(Packet::Skin { player: String::new(), bytes: skin.encode() });
        }
        self.previous_eye = self.session.player.eye();
        // A seated client takes its position from the host; the vehicle moves it.
        if self.lan.ready && self.session.camera.is_some() {
            // v1.14 Track 9: and so does one that sees through an entity.
            self.session.player.tick_view();
            self.lan.predictions.push_back((input, use_state));
        } else if self.lan.ready && self.session.player.vehicle.is_some() {
            // v1.1 Track 2: the flight toggle runs while riding; the host
            // takes the flight from the input's flying bit.
            let jumpable = self.mobs.entities.rides_jumpable(self.session.id, &self.session.player);
            self.session.player.ride_tick(movement, jumpable);
            self.lan.predictions.push_back((input, use_state));
        } else if self.lan.ready {
            self.session.player.apply_effects(&self.session.vitals.effects);
            self.session.player.powder_snow_equipment(&self.session.inventory.armor, self.session.vitals.ticks_frozen);
            self.session.player.wear_boots(crate::enchant::armor_level(
                &self.session.inventory.armor,
                crate::enchant::Enchantment::DepthStrider,
            ));
            self.session.player.solid_entities = self.mobs.entities.solid_boxes_for(&self.session.player);
            self.session.player.tick(movement, &self.world);
            self.lan.predictions.push_back((input, use_state));
        }
        if self.lan.ready {
            // v0.16 Track C: beacon beams from the replicated blocks.
            self.world.tick_beacon_replicas();
            // v0.16 Track F: conduits animate from the replicated blocks.
            self.world.tick_conduit_replicas();
            // The mobs in the cages the host told of.
            if self.tick_rate.runs_normally() {
                self.tick_cages();
            }
            self.tick_particles();
            // v1.0 gap Track 1: Darkness's blend and pulse run on the client.
            self.session.vitals.effects.tick_client_view();
            // The host counts this player's trip; the purple is the client's.
            let touching = super::view::touches_nether_portal(&self.world, &self.session);
            self.portal_seen = self.view.touch_portal(touching);
            let in_portal = self.portal_effect();
            let nausea =
                self.session.vitals.effects.get(voxelcraft::simulation::effects::Effect::Nausea).map(|e| e.ticks);
            self.view.distortion.tick(nausea, in_portal);
            self.tick_lightmap_clock();
            if self.lan.predictions.len() > 128 {
                self.lan.lost = Some("Server stopped acknowledging input".into());
            }
        }
        self.jump_pressed = false;
    }
    /// v1.7 Track 1: the host's pack data is whole: it becomes this guest's
    /// (the recipe book's pages rebuild with the new install), and a new
    /// tree's progress (sent next) comes without toasts, as the first does.
    fn install_lan_packs(&mut self) {
        let previous = voxelcraft::datapack::PreviousIds::capture();
        std::mem::take(&mut self.lan.pack_parts.remote).install();
        previous.rebind(&mut self.session);
        self.recipe_book.packs_changed();
        self.recipe_book.synced = false;
        self.lan.advancements_synced = false;
        self.toasts.forget_advancements();
        let dialogs = std::mem::take(&mut self.lan.pack_parts.dialogs);
        self.receive_lan_dialogs(&dialogs);
        self.tell_unsynced_packs();
    }

    /// v1.10 Track 1 (issue #147): says which of the host's pack data was
    /// too large to send (the built-in data of that kind is used instead).
    fn tell_unsynced_packs(&mut self) {
        for line in self.lan.pack_parts.take_unsynced() {
            self.chat_line(voxelcraft::text::Text::colored(&line, voxelcraft::text::RED));
        }
    }

    fn receive_lan_state(&mut self, snapshot: &Value) {
        if snapshot["harness"] == true {
            self.lan.lost = Some("Headless protocol harness does not serve desktop gameplay".into());
            return;
        }
        let was_dead = self.session.vitals.is_dead();
        let sequence = snapshot["sequence"].as_u64().unwrap_or(0) as u32;
        while self.lan.predictions.front().is_some_and(|(i, _)| i.sequence <= sequence) {
            self.lan.predictions.pop_front();
        }
        let mut own = Agent::new(self.session.player.pos);
        apply(&mut own, &snapshot["self"]);
        self.receive_camera(&mut own.session, &snapshot["self"]["camera"]);
        // v0.18 Track 5: the host's copy of this guest's recipe book; its
        // settings are taken only the first time (the guest changes them).
        if let Some(text) = snapshot["recipe_book"].as_str() {
            self.session.recipe_book.sync_from(text, !self.recipe_book.synced);
        }
        if let Some(text) = snapshot["advancements"].as_str() {
            self.receive_advancements(text);
        }
        // v1.5 Track 2: the host's scoreboard displays and teams.
        self.apply_scoreboard_json(&snapshot["scoreboard"]);
        // v1.4 Track 1: the host's answer to `Statistics::new`.
        if let Some(text) = snapshot["statistics"].as_str() {
            self.lan.statistics = Some(voxelcraft::session::stats::Stats::parse(text));
        }
        let limited = if snapshot["limited_crafting"] == true { "true" } else { "false" };
        let _ = self.gamerules.set("limited_crafting", limited);
        // v1.10 Track 6: a host from before v1.10 sends none (full F3).
        let reduced = if snapshot["reduced_debug_info"] == true { "true" } else { "false" };
        let _ = self.gamerules.set("reduced_debug_info", reduced);
        // The host's draw is authoritative (a charged crossbow fired and
        // reloading, say) once it has seen this client's latest use press or
        // release; until then the local prediction stands.
        // Once the host has seen the latest use press or release, every
        // queued input belongs to the hold it reports, so its draw state
        // (a crossbow finishing loading, say) also overrides theirs.
        let settled = sequence >= self.lan.use_edge_sequence;
        let shown = own.session.using(own.selected);
        if settled {
            self.lan.predicted_draw = snapshot["self"]["drawing"].as_u64().map(|slot| slot as usize);
            self.lan.predicted_main_used = snapshot["self"]["main_used"] == true;
            let hand = if shown.is_some_and(|u| u.off) { Hand::Off } else { Hand::Main };
            self.lan.predicted_eating = (snapshot["self"]["consuming"] == true).then_some((own.selected, hand));
            self.lan.predicted_hold = shown
                .filter(|_| self.lan.predicted_eating.is_none())
                .and_then(|u| Lan::other_hold(own.selected, u.off, u.animation));
        }
        // The client owns its look, except that a respawn faces the host's
        // respawn angle (Java's respawn transition sets the rotation).
        let respawns = snapshot["self"]["respawns"].as_u64();
        let respawned = self.lan.respawns.zip(respawns).is_some_and(|(seen, now)| seen != now);
        self.lan.respawns = respawns;
        if respawned {
            self.view.distortion.reset();
        }
        // v1.14 Track 9: and what it sees through turns it.
        let (yaw, pitch) = if respawned || own.session.camera.is_some() {
            (own.session.player.yaw, own.session.player.pitch)
        } else {
            (self.session.player.yaw, self.session.player.pitch)
        };
        self.previous_eye = self.session.player.eye();
        self.session.player = own.session.player;
        self.session.player.yaw = yaw;
        self.session.player.pitch = pitch;
        if respawned {
            self.session.player.enter_level();
        }
        self.session.mode = own.session.mode;
        self.session.camera = own.session.camera;
        self.session.inventory = self.lan.inventory.current.clone();
        self.lan.inventory_revision = self.lan.inventory.revision;
        let previous = std::mem::take(&mut self.session.vitals.effects);
        self.session.vitals = own.session.vitals;
        // Sample the host's remaining time once. Replaying movement never
        // ticks it. Expired cooldowns and older hosts send no field.
        let cooldowns = &snapshot["self"]["use_cooldowns"];
        let seconds = |key: &str| cooldowns[key].as_f64().unwrap_or_default().clamp(0., f64::from(f32::MAX)) as f32;
        self.session.vitals.pearl_cooldown = seconds("pearl");
        self.session.vitals.wind_charge_cooldown = seconds("wind");
        self.session.vitals.chorus_cooldown = seconds("chorus");
        self.session.vitals.horn_cooldown = seconds("horn");
        self.session
            .show_shield_cooldown(cooldowns["shield"].as_u64().and_then(|n| n.try_into().ok()).unwrap_or_default());
        // v1.0 gap Track 1: the client's own Darkness blend and tick count.
        self.session.vitals.effects.keep_client_view(&previous, !self.lan.ready);
        // The host sends `/attribute`'s changes; what the held and worn
        // stacks add is worked out here, and the health is read under it.
        self.session.sync_gear(own.selected);
        self.session.vitals.restore_boosted_health(snapshot["self"]["health"].as_f64().unwrap_or(20.0) as f32);
        self.session.sleeping = own.session.sleeping;
        self.session.show_using(shown);
        self.session.set_saved_by(snapshot["self"]["totem"].as_str().and_then(stack_from_str).flatten());
        // R11f: the parrots the host keeps on this player's shoulders.
        self.session.shoulders.variants = own.session.shoulders.variants;
        if !self.lan.ready {
            self.body.actions.selected = own.selected;
            self.previous_eye = self.session.player.eye();
            self.view.meet();
        }
        // A wet Riptide trident takes priority over an offhand meal.
        // Replay must see the same rain level as the next local input.
        self.day_time = snapshot["time"].as_f64().unwrap_or(self.day_time);
        self.day_count = snapshot["day_count"].as_i64().unwrap_or(self.day_count);
        self.end_clock = snapshot["end_clock"].as_i64().unwrap_or(self.end_clock);
        self.weather.raining = snapshot["rain"] == true;
        self.weather.strength = snapshot["rain_strength"].as_f64().unwrap_or(0.0) as f32;
        self.weather.thundering = snapshot["thunder"] == true;
        self.weather.thunder = snapshot["thunder_strength"].as_f64().unwrap_or(0.0) as f32;
        self.update_level_environment();
        let seated = self.session.player.vehicle.is_some() || self.session.camera.is_some();
        // Carry the host's draw through the queue: with every use press
        // acknowledged, a queued input can only end it (use released or
        // another slot selected), never start one.
        let mut running = self.lan.predicted_draw;
        let mut predictions = std::mem::take(&mut self.lan.predictions);
        for (input, sampled) in predictions.iter_mut().filter(|_| !seated) {
            let input = *input;
            self.session.player.yaw = input.yaw;
            self.session.player.pitch = input.pitch;
            self.session.player.apply_effects(&self.session.vitals.effects);
            self.session.player.powder_snow_equipment(&self.session.inventory.armor, self.session.vitals.ticks_frozen);
            // Sprint eligibility comes from the host's vitals just applied;
            // the use state is the sampled one, unless settled above.
            let slot = usize::from(input.selected).min(8);
            self.session.sync_gear(slot);
            if running.is_some_and(|drawn| drawn != slot || input.buttons & 16 == 0) {
                running = None;
            }
            let drawing = if settled { running == Some(slot) } else { sampled.drawing };
            if settled {
                // Food can start again during the same hold after looking
                // away from a statue. Recheck each replayed view from the
                // host's consumption state, rather than copying one snapshot
                // over newer inputs or retaining a completed bite forever.
                sampled.eating = self.lan.sample_eating(
                    &self.session,
                    &self.world,
                    &input,
                    false,
                    drawing || sampled.bundle || sampled.horn,
                );
                sampled.other_slow = self.lan.predicted_hold == Some((slot, true));
            }
            let movement = self.lan_movement(&input, LanUse { drawing, ..*sampled });
            self.session.player.solid_entities = self.mobs.entities.solid_boxes_for(&self.session.player);
            self.session.player.tick(movement, &self.world);
        }
        self.lan.predictions = predictions;
        if settled && !seated {
            self.lan.predicted_draw = running;
        }
        self.session.player.yaw = yaw;
        self.session.player.pitch = pitch;
        self.lan.ready = true;
        self.world.release_unloads();
        // View distance: the client's own setting, capped by what the host streams.
        if let Some(view) = snapshot["view"].as_i64() {
            let want =
                (view as i32).min(self.lan.offline_render_distance.unwrap_or(LAN_VIEW_MAX)).clamp(2, LAN_VIEW_MAX);
            if want != self.settings.render_distance {
                self.settings.render_distance = want;
                self.world.set_render_distance(want);
            }
        }
        self.set_lan_inventory_open(snapshot["open"] == true);
        if let Some(text) = snapshot["wood"].as_str() {
            self.world.replace_wood(text);
        }
        if let Some(text) = snapshot["copper_golem_statues"].as_str() {
            self.world.replace_copper_golem_statues(text);
        }
        if let Some(text) = snapshot["kept"].as_str() {
            self.world.replace_kept(text);
        }
        if let Some(text) = snapshot["workstations"].as_str() {
            self.world.replace_workstations(text);
        }
        self.world.apply_shulker_lids(&snapshot["shulker_lids"]);
        self.world.apply_lids(&snapshot["lids"]);
        self.world.apply_moving_pistons(&snapshot["moving_pistons"]);
        self.lan.raid_bar = raid_bar_from(&snapshot["raid_bar"]);
        // An older host sends none, and a crowded snapshot sheds them: the
        // bars change only when the host sends a list (empty when none).
        if let Some(bars) = snapshot["boss_bars"].as_array() {
            self.lan.boss_bars = bars.iter().filter_map(voxelcraft::bossbar::Shown::from_json).collect();
        }
        if let Some(spawn) = vector(&snapshot["world_spawn"]) {
            self.world_spawn = spawn.as_ivec3();
            self.world_spawn_dimension =
                snapshot["world_spawn_dimension"].as_str().and_then(Dimension::from_name).unwrap_or_default();
        }
        // v1.0 R17c: older hosts don't say; their guests keep Survival's.
        if let Some(hardcore) = snapshot["hardcore"].as_bool() {
            self.hardcore = hardcore;
        }
        self.world.apply_emerging(&snapshot["emerging"]);
        self.world.apply_bells(&snapshot["bells"]);
        // v1.3 Track 3 (BLD-05b): wobbling decorated pots near the player.
        self.world.apply_pot_wobbles(&snapshot["pot_wobbles"]);
        // v1.2 Track 5 (BLD-05b): the sides of the pots near the player.
        if let Some(text) = snapshot["pots"].as_str() {
            self.world.replace_pots(text);
        }
        // An older host sends neither.
        self.world.apply_campfires(&snapshot["campfires"]);
        self.world.apply_cages(&snapshot["cages"]);
        // v1.7 Track 5: the host's `/fillbiome` cells in this level.
        if let Some(text) = snapshot["biome_edits"].as_str() {
            self.world.replace_biome_edits(voxelcraft::world::biome_edits::BiomeEdits::load(text));
        }
        // v1.2 Track 5 (BLD-05a): the host's overlay message for this player.
        if let Some(text) = snapshot["overlay"].as_str() {
            self.show_popup(text);
        }
        // A respawn or teleport can put the new sounds far outside the
        // previous frame's audible range. The mixer checks distance as
        // soon as it receives Play, before the next update_audio.
        if snapshot["shown"].is_array()
            || snapshot["elder_curse"] == true
            || snapshot["sounds"].as_array().is_some_and(|a| !a.is_empty())
        {
            self.sync_listeners();
        }
        self.apply_shown(&snapshot["shown"]);
        if let Some(sound) = snapshot["elder_curse"].as_bool() {
            self.view.show_elder_curse(self.client_ticks, &mut self.audio, self.session.player.pos, sound);
        }
        let edit = &snapshot["sign_edit"];
        if let Some(serial) = edit["serial"].as_u64().and_then(|n| u32::try_from(n).ok()) {
            if self.lan.sign_serial != Some(serial)
                && let Some(editor) = super::sign_edit::SignEdit::from_lan(serial, edit)
            {
                self.lan.sign_serial = Some(serial);
                self.open_game_screen(editor);
            }
        } else {
            self.lan.sign_serial = None;
        }
        // v1.6 Track 6: the guest's operator status (a guest runs no
        // world tick, so its operator flag and tab follow here).
        let operator = snapshot["operator"] == true;
        if self.lan.operator != operator {
            self.console.clear_suggestions();
            self.lan.operator = operator;
        }
        self.sync_operators();
        // A single numbered screen request carries the host's block data.
        let edit = &snapshot["command_edit"];
        if let Some(serial) = edit["serial"].as_u64()
            && serial as u32 != self.lan.command_serial
        {
            if let Some(opened) = super::jigsaw_edit::Edit::from_json(&edit["data"]["jigsaw"]) {
                self.lan.command_serial = serial as u32;
                self.show_jigsaw(opened);
            } else if let Some(opened) = super::command_block_edit::Opened::from_json(&edit["data"]) {
                self.lan.command_serial = serial as u32;
                self.open_command_block_edit(opened);
            }
        }
        if snapshot["structure_edit"].is_object() {
            self.open_remote_structure(&snapshot["structure_edit"]);
        }
        self.world.receive_structure_boxes(&snapshot["structure_boxes"]);
        // The inventory for a held book always precedes this request.
        let open = &snapshot["book_open"];
        if let Some(serial) = open["serial"].as_u64()
            && serial as u32 != self.lan.book_serial
            && open["slot"].as_u64().is_some_and(|slot| self.open_held_book(slot as usize))
        {
            self.lan.book_serial = serial as u32;
        }
        let c = &snapshot["container"];
        let pos = vector(&c["pos"]).map(|p| p.as_ivec3());
        // Any other screen takes back an earlier ender chest's loan, so a
        // chest later placed in that cell isn't hidden behind it.
        if c["kind"] != "ender_chest"
            && let Some(lent) = self.world.lent_chest()
        {
            self.world.take_lent_chest(lent);
        }
        if c["kind"] != "mod" {
            self.session.show_lan_menu(None);
        }
        self.body.container = match (c["kind"].as_str(), pos) {
            (Some("mod"), _) => self.receive_lan_menu(c),
            (Some("chest"), Some(p)) => {
                if let Some(text) = c["state"].as_str() {
                    self.world.load_chests(&format!("{},{},{}={text}", p.x, p.y, p.z));
                }
                if let (Some(q), Some(text)) =
                    (vector(&c["partner"]).map(|q| q.as_ivec3()), c["partner_state"].as_str())
                {
                    self.world.load_chests(&format!("{},{},{}={text}", q.x, q.y, q.z));
                }
                if let Some(mask) = c["crafter_disabled"].as_u64().and_then(|m| u16::try_from(m).ok()) {
                    self.world.set_crafter_disabled_mask(p, mask);
                }
                if let Some(position) = c.get("jukebox_playlist") {
                    let position = position.as_i64().and_then(|v| i32::try_from(v).ok());
                    self.world.set_jukebox_playlist(p - glam::IVec3::Y, position);
                }
                Container::Chest(p)
            }
            // The host keeps each player's ender inventory; this copy is lent
            // to the screen, like the keyboard player's own.
            (Some("ender_chest"), Some(p)) => {
                if let Some(chest) = c["state"].as_str().and_then(crate::world::chest::Chest::deserialize) {
                    self.world.lend_chest(p, chest);
                }
                Container::Chest(p)
            }
            (Some("furnace"), Some(p)) => {
                if let Some(text) = c["state"].as_str() {
                    self.world.load_furnaces(&format!("{},{},{}={text}", p.x, p.y, p.z));
                }
                Container::Furnace(p)
            }
            (Some("brewing"), Some(p)) => {
                if let Some(text) = c["state"].as_str() {
                    self.world.load_brewing_stands(&format!("{},{},{}={text}", p.x, p.y, p.z));
                }
                Container::Brewing(p)
            }
            (Some("enchanting"), Some(p)) => Container::Enchanting(p),
            (Some("anvil"), Some(p)) => Container::Anvil(p),
            (Some("grindstone"), Some(p)) => Container::Grindstone(p),
            (Some("smithing"), Some(p)) => Container::Smithing(p),
            (Some(kind @ ("stonecutter" | "loom" | "cartography")), Some(p)) => {
                self.session.work_choice = c["choice"].as_u64().and_then(|v| u16::try_from(v).ok());
                self.session.work_input =
                    c["input"].as_u64().and_then(|v| u16::try_from(v).ok()).map(crate::item::Item);
                match kind {
                    "stonecutter" => Container::Stonecutter(p),
                    "loom" => Container::Loom(p),
                    _ => Container::Cartography(p),
                }
            }
            (Some("trading"), _) => match c["trade"]["id"].as_u64() {
                Some(id) => {
                    self.session.work_choice = c["choice"].as_u64().and_then(|v| u16::try_from(v).ok());
                    Container::Trading(id)
                }
                None => Container::Inventory,
            },
            (Some("vehicle"), _) => match c["id"].as_u64().and_then(|id| u32::try_from(id).ok()) {
                Some(id) => Container::Minecart(id),
                None => Container::Inventory,
            },
            (Some("beacon"), Some(p)) => {
                self.session.work_choice = c["choice"].as_u64().and_then(|v| u16::try_from(v).ok());
                Container::Beacon(p)
            }
            (Some("crafting"), _) => Container::CraftingTable(None),
            _ => Container::Inventory,
        };
        self.session.work = [None; 3];
        if let Some(work) = c["work"].as_array() {
            for (slot, v) in self.session.work.iter_mut().zip(work) {
                *slot = v.as_str().and_then(stack_from_str).flatten();
            }
        }
        let grid_size = if snapshot["grid_size"] == 3 { 3 } else { 2 };
        self.craft =
            self.lan.inventory.grid.filter(|grid| grid.size == grid_size).unwrap_or_else(|| Grid::new(grid_size));
        if let Some(players) = snapshot["players"].as_array() {
            self.agents.players.retain(|n, _| players.iter().any(|p| p["name"] == *n && p["id"] != self.lan.id));
            for p in players.iter().take(40).filter(|p| p["id"] != self.lan.id) {
                let Some(name) = p["name"].as_str().filter(|n| voxelcraft::control::valid_name(n)) else { continue };
                if !self.agents.players.contains_key(name) {
                    self.agents.insert(name.into(), Agent::new(vector(&p["pos"]).unwrap_or(self.session.player.pos)));
                }
                let bot = self.agents.players.get_mut(name).unwrap();
                bot.active = true;
                apply(&mut bot.agent, p);
                let moved = bot.agent.session.player.pos - bot.agent.previous_pos;
                let alive = !bot.agent.session.vitals.is_dead();
                bot.agent.session.player.tick_replica(moved, alive);
                bot.hand.set_swing_time(p["swing"].as_f64().map(|t| t as f32));
                bot.hand.set_off_swing_time(p["off_swing"].as_f64().map(|t| t as f32));
                bot.id = voxelcraft::entity::PlayerId(p["id"].as_u64().unwrap_or(0) as u32);
                // v1.0 R17c: their outer layers and main arm (older hosts
                // send neither: Java's defaults).
                bot.look = (
                    ModelParts(p["parts"].as_u64().map_or(ModelParts::ALL.0, |v| v as u8 & ModelParts::ALL.0)),
                    p["lh"] == true,
                );
            }
        }
        if let Some(mobs) = snapshot["mobs"].as_array() {
            let mut previous: BTreeMap<_, _> =
                std::mem::take(&mut self.mobs.entities.mobs).into_iter().map(|m| (m.uid, m)).collect();
            for m in mobs.iter().take(MAX_MOBS) {
                let f = |i: usize| m["m"].get(i).and_then(Value::as_f64);
                let kind = m["m"]
                    .get(1)
                    .and_then(Value::as_u64)
                    .and_then(|k| MobKind::from_lan_index(usize::try_from(k).ok()?));
                let (Some(kind), Some(x), Some(y), Some(z)) = (kind, f(2), f(3), f(4)) else { continue };
                let pos = DVec3::new(x, y, z);
                if !pos.is_finite() {
                    continue;
                }
                let Some(uid) = m["m"][0].as_u64().and_then(|id| u32::try_from(id).ok()) else { continue };
                let old = previous.remove(&uid).filter(|m| m.kind == kind);
                let known = old.is_some();
                let mut mob = old.unwrap_or_else(|| crate::entity::Mob::new(kind, pos, 0.0));
                mob.previous_pos = mob.pos;
                // v0.18 Track 6: turn and walk smoothly from the last snapshot's pose.
                let before = mob.pose_values();
                mob.pos = pos;
                mob.uid = uid;
                mob.yaw = f(5).unwrap_or(0.0) as f32;
                mob.head_yaw = f(6).unwrap_or(0.0) as f32;
                mob.head_pitch = f(7).unwrap_or(0.0) as f32;
                mob.health = f(8).unwrap_or(20.0) as f32;
                mob.hurt = f(9).unwrap_or(0.0) as f32;
                mob.dying = f(10).filter(|d| *d >= 0.0).map(|d| d as f32);
                let max_size = if matches!(kind, MobKind::MagmaCube | MobKind::Slime) { 127.0 } else { 4.0 };
                mob.size = f(11).unwrap_or(1.0).clamp(1.0, max_size) as u8;
                mob.baby = f(12) == Some(1.0);
                // v1.14: `ClientLevel.tickEntities` leaves out what is frozen
                // (`isEntityFrozen`): in a frozen game a mob moves on only
                // with the host's own (a `/tick step`).
                let tick = m["m"][13].as_u64().and_then(|t| u32::try_from(t).ok());
                let still = !self.tick_rate.runs_normally() && (!known || tick == Some(mob.tick_count));
                if let Some(tick) = tick {
                    // animate_replica advances the clock once, including on
                    // first sight and after a gap in the stream.
                    mob.tick_count = tick.wrapping_sub(u32::from(!still));
                }
                mob.apply_lan_look(m);
                mob.set_offer_flower_tick(m["flower"].as_i64().map_or(0, |t| t.clamp(0, 400) as i32));
                if let Some(t) = m["tc"].as_f64() {
                    mob.set_tentacle_cycle(t as f32);
                }
                if let Some(bee) = mob.bee.as_mut() {
                    bee.rolling = m["roll"] == true;
                }
                mob.burning = m["fire"] == true;
                if let Some(v) = mob.villager.as_mut() {
                    let c = m["sad"].as_u64().unwrap_or(0);
                    v.unhappy = c.min(u64::from(voxelcraft::entity::villager::UNHAPPY_TICKS)) as u8;
                }
                // v1.3 Track 3 (UX-02): mob invisibility and illusioner images.
                if m["invis"] == true {
                    mob.effects.add(voxelcraft::simulation::effects::Effect::Invisibility, 0, 200);
                } else {
                    mob.effects.remove(voxelcraft::simulation::effects::Effect::Invisibility);
                }
                mob.illusion = if m["invis"] == true && mob.kind == crate::entity::MobKind::Illusioner {
                    parse_illusion(&m["il"])
                } else {
                    None
                };
                mob.riding = m["r"].as_u64().and_then(|r| u32::try_from(r).ok());
                if !still {
                    mob.animate_replica(voxelcraft::simulation::TICK_SECONDS as f32);
                }
                // Between full looks derive the walk from movement. On a
                // refresh take the host's result for this tick instead.
                if m["walk"].is_array() || m["look"].is_object() || mob.hurt > 0.0 {
                    let walk = &m["walk"];
                    let cap = f64::from(motion::walk_rule(kind).cap.max(motion::HURT_KICK));
                    // Bound accumulated strides by the tick counter's range
                    // before render_pose triples them for a baby.
                    let limit = cap * f64::from(u32::MAX);
                    mob.limb_phase = walk[0].as_f64().map_or(0.0, |x| x.clamp(0.0, limit) as f32);
                    mob.limb_amp = walk[1].as_f64().map_or(0.0, |x| x.clamp(0.0, cap) as f32);
                }
                mob.anim.tail_counter = m["tail"].as_u64().unwrap_or(0).min(8) as u8;
                mob.previous_pose = if known { before } else { mob.pose_values() };
                self.mobs.entities.mobs.push(mob);
            }
        } else {
            // The host shed the entire list. No pose in this level is
            // current and its next snapshot will resend the full looks.
            self.mobs.entities.mobs.clear();
        }
        if let Some(carts) = snapshot["carts"].as_array() {
            let previous: BTreeMap<u32, (DVec3, f32, Option<DVec3>)> =
                self.mobs.entities.minecarts.iter().map(|c| (c.id, (c.pos, c.yaw, c.leash_pos))).collect();
            self.mobs.entities.minecarts = carts
                .iter()
                .take(64)
                .filter_map(|c| {
                    let mut cart = crate::entity::minecart::Minecart::deserialize(c["cart"].as_str()?)?;
                    let before = previous.get(&cart.id).copied().unwrap_or((cart.pos, cart.yaw, None));
                    (cart.previous_pos, cart.previous_yaw) = (before.0, before.1);
                    cart.paddle = c["paddle"].as_f64().unwrap_or(0.0) as f32;
                    cart.leash_pos = c["rope"].as_array().and_then(|a| {
                        let v: Vec<f64> = a.iter().filter_map(|x| x.as_f64()).collect();
                        (v.len() == 3).then(|| DVec3::new(v[0], v[1], v[2]))
                    });
                    if let Some(end) = cart.leash_pos {
                        cart.rope.moved(before.2, end);
                    }
                    cart.boat.bubble_angle_o = c["bubble"][0].as_f64().unwrap_or(0.0) as f32;
                    cart.boat.bubble_angle = c["bubble"][1].as_f64().unwrap_or(0.0) as f32;
                    cart.boat.eye_under = c["bubble"][2].as_bool().unwrap_or(false);
                    cart.apply_boat_look(c);
                    cart.sample_light(&self.world);
                    Some(cart)
                })
                .collect();
        }
        // Screens that show mob state: the merchant's offers and a mount's storage.
        let c = &snapshot["container"];
        if c["kind"] == "trading"
            && let Some(uid) = c["uid"].as_u64()
            && let Some(m) = self.mobs.entities.mobs.iter_mut().find(|m| m.uid as u64 == uid)
        {
            m.apply_trade_view(&c["trade"]);
        }
        if c["kind"] == "vehicle"
            && let Some(id) = c["id"].as_u64().and_then(|id| u32::try_from(id).ok())
            && let Some(s) = self.mobs.entities.mount_mut(id).and_then(|m| m.mount.as_mut())
        {
            s.tame = true;
            s.chest = c["chest"] == true;
            s.strength = c["strength"].as_u64().unwrap_or(3).clamp(1, 5) as u8;
            s.slots = [None; 17];
            for (slot, v) in s.slots.iter_mut().zip(c["slots"].as_array().into_iter().flatten()) {
                *slot = v.as_str().and_then(stack_from_str).flatten();
            }
        }
        self.lan.remote_cracks = snapshot["cracks"]
            .as_array()
            .map(|c| {
                c.iter()
                    .take(crate::render::MAX_CRACKS)
                    .filter_map(|c| {
                        let i = |k: usize| c.get(k).and_then(Value::as_i64).and_then(|v| i32::try_from(v).ok());
                        Some((IVec3::new(i(0)?, i(1)?, i(2)?), c.get(3)?.as_f64()?.clamp(0.0, 1.0) as f32))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if let Some(sounds) = snapshot["sounds"].as_array() {
            for s in sounds.iter().take(96) {
                let f = |i: usize| s.get(i).and_then(Value::as_f64);
                let (Some(sound), Some(x), Some(y), Some(z), Some(gain), Some(lo), Some(hi)) = (
                    s.get(0).and_then(Value::as_u64).and_then(|k| crate::audio::sounds::Sound::from_key(k as usize)),
                    f(1),
                    f(2),
                    f(3),
                    f(4),
                    f(5),
                    f(6),
                ) else {
                    continue;
                };
                let pos = DVec3::new(x, y, z);
                if pos.is_finite() {
                    let pitch = (lo.clamp(0.1, 4.0) as f32, hi.clamp(0.1, 4.0) as f32);
                    // The host's category for this play, else the sound's own.
                    let source = s
                        .get(7)
                        .and_then(Value::as_u64)
                        .and_then(|i| crate::audio::SoundSource::ALL.get(i as usize).copied())
                        .unwrap_or(sound.source());
                    self.audio.play_in(source, sound, Some(pos), gain.clamp(0.0, 4.0) as f32, pitch);
                }
            }
        }
        self.apply_lan_sound_instances(snapshot["loops"].as_array().map(Vec::as_slice).unwrap_or_default());
        if let Some(effects) = snapshot["effects"].as_array() {
            let setting = self.settings.particles;
            for e in effects.iter().take(128) {
                if let Some(request) = crate::particles::Request::from_json(e) {
                    if let crate::particles::Request::Honey { pos, sound: true, .. } = request {
                        self.audio.play(crate::audio::Sound::HoneySlide, Some(pos), 1.0, (1.0, 1.0));
                    }
                    self.particles.request(request, setting, &self.world);
                }
            }
        }
        if snapshot["extras"].is_object() {
            self.mobs.entities.apply_replica_extras(&snapshot["extras"]);
        } else {
            // A shed snapshot must not leave an old, clickable box behind.
            self.mobs.entities.displays.clear();
        }
        if let Some(falling) = snapshot["falling"].as_array() {
            self.world.apply_falling_snapshot(falling);
        }
        self.mobs.entities.arrows.clear();
        if let Some(arrows) = snapshot["arrows"].as_array() {
            for a in arrows.iter().take(256) {
                self.mobs.entities.arrows.extend(crate::entity::Arrow::from_replica(a, vector));
            }
        }
        // Item frames, paintings and armor stands; a shed list keeps the last copy.
        if let Some(decor) = snapshot["decor"].as_str() {
            self.mobs.entities.replace_decor(decor);
        }
        let old_items = std::mem::take(&mut self.mobs.entities.items);
        if let Some(items) = snapshot["items"].as_str() {
            self.mobs.entities.load_items(items);
            for item in &mut self.mobs.entities.items {
                if let Some(old) = old_items
                    .iter()
                    .filter(|old| old.stack == item.stack && old.pos.distance_squared(item.pos) < 4.0)
                    .min_by(|a, b| a.pos.distance_squared(item.pos).total_cmp(&b.pos.distance_squared(item.pos)))
                {
                    item.previous_pos = old.pos;
                    item.phase = old.phase;
                }
            }
        }
        self.find_seen_through(&snapshot["self"]["camera"]);
        if self.session.vitals.is_dead() {
            self.set_grab(false);
        } else if was_dead {
            self.set_grab(!self.menu.is_open());
        }
    }
}

// Only bounded, supported slot kinds cross the network. Validate against the actual host screen.
pub(super) fn encode_slot(slot: SlotRef) -> Option<u16> {
    Some(match slot {
        SlotRef::Inventory(i) => i as u16,
        SlotRef::Craft(i) => 100 + i as u16,
        SlotRef::CraftResult => 109,
        SlotRef::Chest(i) => 200 + i as u16,
        SlotRef::FurnaceInput => 300,
        SlotRef::FurnaceFuel => 301,
        SlotRef::FurnaceOutput => 302,
        SlotRef::Armor(piece) => 400 + piece as u16,
        SlotRef::Offhand => 404,
        SlotRef::BrewBottle(i) if i < 3 => 500 + i as u16,
        SlotRef::BrewIngredient => 503,
        SlotRef::BrewFuel => 504,
        SlotRef::EnchantItem => 510,
        SlotRef::EnchantLapis => 511,
        SlotRef::EnchantOffer(i) if i < 3 => 512 + i as u16,
        SlotRef::AnvilLeft => 520,
        SlotRef::AnvilRight => 521,
        SlotRef::AnvilResult => 522,
        SlotRef::SmithTemplate => 530,
        SlotRef::SmithBase => 531,
        SlotRef::SmithAddition => 532,
        SlotRef::SmithResult => 533,
        SlotRef::Trade(i) if i < 10 => 540 + i as u16,
        // v1.0 R17c: the merchant's payment slots and result.
        SlotRef::TradePay(i) if i < 2 => 570 + i as u16,
        SlotRef::TradeResult => 572,
        // v0.15 Track B workstations.
        SlotRef::CutInput => 550,
        SlotRef::CutResult => 551,
        SlotRef::LoomBanner => 552,
        SlotRef::LoomDye => 553,
        SlotRef::LoomPattern => 554,
        SlotRef::LoomResult => 555,
        SlotRef::MapInput => 556,
        SlotRef::MapExtra => 557,
        SlotRef::MapResult => 558,
        SlotRef::CutRecipe(i) if i < 100 => 600 + i as u16,
        SlotRef::LoomChoice(i) if i < 100 => 700 + i as u16,
        // v0.16 Track C: the beacon's payment slot and buttons.
        SlotRef::BeaconPayment => 560,
        SlotRef::BeaconPower(i) if i < 7 => 561 + u16::from(i),
        SlotRef::BeaconDone => 568,
        SlotRef::BeaconCancel => 569,
        // A plain creative stack keeps the code older hosts read: its place
        // in `Item::creative_palette`. v0.18 Track 4: other stacks (potions,
        // enchanted books, rockets) are 20000 + tab x 1000 + their place in
        // that tab of `creative::catalogue`. v1.6 Track 6: of
        // `operator_catalogue`, whose tabs are the same but for Operator
        // Utilities, so an operator guest's picks there have codes too
        // (the host checks them, [`palette_pick_allowed`]).
        SlotRef::Palette(stack) => {
            match crate::item::Item::creative_palette().position(|i| Stack::new(i, 1) == stack) {
                Some(i) if i < 19_000 => 1000 + i as u16,
                _ => {
                    let c = voxelcraft::creative::operator_catalogue();
                    let (t, i) = (0..c.tabs.len())
                        .find_map(|t| c.tabs[t].items.iter().position(|&s| s == stack).map(|i| (t, i)))?;
                    if i >= 1000 {
                        return None;
                    }
                    20_000 + t as u16 * 1000 + i as u16
                }
            }
        }
        SlotRef::Destroy => 405,
        SlotRef::PaletteEmpty => 406,
        _ => return None,
    })
}
/// v1.6 Track 6: whether a guest may take `slot`'s stack from the creative
/// palette: anything the non-operator catalogue offers, and the Operator
/// Utilities items only for a player who may use game master blocks (Java's
/// `CreativeModeTabs` shows the tab only with `hasPermissions`). Java's
/// server takes any creative slot packet; the host checks, as the v1.6 plan
/// asks, so a guest without the tab can't take what it doesn't show.
fn palette_pick_allowed(slot: SlotRef, game_master: bool) -> bool {
    match slot {
        SlotRef::Palette(stack) => game_master || !voxelcraft::creative::operator_only(&stack),
        _ => true,
    }
}

fn decode_slot(slot: u16, container: Container, mode: GameMode, grid_size: usize) -> Option<SlotRef> {
    match slot {
        0..=35 => Some(SlotRef::Inventory(slot as usize)),
        100..=108 if (slot - 100) < (grid_size * grid_size) as u16 => Some(SlotRef::Craft((slot - 100) as usize)),
        109 => Some(SlotRef::CraftResult),
        200..=253
            if matches!(
                container,
                Container::Chest(_) | Container::EnderChest(_) | Container::Minecart(_) | Container::Mod(_)
            ) =>
        {
            Some(SlotRef::Chest((slot - 200) as usize))
        }
        500..=504 if matches!(container, Container::Brewing(_)) => Some(match slot {
            503 => SlotRef::BrewIngredient,
            504 => SlotRef::BrewFuel,
            i => SlotRef::BrewBottle((i - 500) as usize),
        }),
        510..=514 if matches!(container, Container::Enchanting(_)) => Some(match slot {
            510 => SlotRef::EnchantItem,
            511 => SlotRef::EnchantLapis,
            i => SlotRef::EnchantOffer((i - 512) as usize),
        }),
        520..=522 if matches!(container, Container::Anvil(_) | Container::Grindstone(_)) => Some(match slot {
            520 => SlotRef::AnvilLeft,
            521 => SlotRef::AnvilRight,
            _ => SlotRef::AnvilResult,
        }),
        530..=533 if matches!(container, Container::Smithing(_)) => Some(match slot {
            530 => SlotRef::SmithTemplate,
            531 => SlotRef::SmithBase,
            532 => SlotRef::SmithAddition,
            _ => SlotRef::SmithResult,
        }),
        540..=549 if matches!(container, Container::Trading(_)) => Some(SlotRef::Trade((slot - 540) as usize)),
        570..=572 if matches!(container, Container::Trading(_)) => {
            Some(if slot == 572 { SlotRef::TradeResult } else { SlotRef::TradePay((slot - 570) as usize) })
        }
        550 | 551 | 600..=699 if matches!(container, Container::Stonecutter(_)) => Some(match slot {
            550 => SlotRef::CutInput,
            551 => SlotRef::CutResult,
            i => SlotRef::CutRecipe((i - 600) as usize),
        }),
        552..=555 | 700..=799 if matches!(container, Container::Loom(_)) => Some(match slot {
            552 => SlotRef::LoomBanner,
            553 => SlotRef::LoomDye,
            554 => SlotRef::LoomPattern,
            555 => SlotRef::LoomResult,
            i => SlotRef::LoomChoice((i - 700) as usize),
        }),
        556..=558 if matches!(container, Container::Cartography(_)) => Some(match slot {
            556 => SlotRef::MapInput,
            557 => SlotRef::MapExtra,
            _ => SlotRef::MapResult,
        }),
        560..=569 if matches!(container, Container::Beacon(_)) => Some(match slot {
            560 => SlotRef::BeaconPayment,
            568 => SlotRef::BeaconDone,
            569 => SlotRef::BeaconCancel,
            i => SlotRef::BeaconPower((i - 561) as u8),
        }),
        300..=302 if matches!(container, Container::Furnace(_)) => Some(match slot {
            300 => SlotRef::FurnaceInput,
            301 => SlotRef::FurnaceFuel,
            _ => SlotRef::FurnaceOutput,
        }),
        400..=403 if container == Container::Inventory => Some(SlotRef::Armor(match slot {
            400 => crate::item::ArmorPiece::Helmet,
            401 => crate::item::ArmorPiece::Chestplate,
            402 => crate::item::ArmorPiece::Leggings,
            _ => crate::item::ArmorPiece::Boots,
        })),
        404 if container == Container::Inventory => Some(SlotRef::Offhand),
        405 if mode.is_creative() && container == Container::Inventory => Some(SlotRef::Destroy),
        406 if mode.is_creative() && container == Container::Inventory => Some(SlotRef::PaletteEmpty),
        20_000.. if mode.is_creative() && container == Container::Inventory => {
            let (t, i) = ((slot - 20_000) / 1000, (slot - 20_000) % 1000);
            let tab = voxelcraft::creative::operator_catalogue().tabs.get(t as usize)?;
            tab.items.get(i as usize).copied().map(SlotRef::Palette)
        }
        1000.. if mode.is_creative() && container == Container::Inventory => crate::item::Item::creative_palette()
            .nth((slot - 1000) as usize)
            .map(|item| SlotRef::Palette(Stack::new(item, 1))),
        _ => None,
    }
}

impl Game {
    pub(super) fn lan_ui(&self, ui: &mut crate::render::ui::Ui) {
        // v1.5 Track 2: Java's Tab list, with the list objective's scores
        // (in a LAN game, with other players, or with a list objective).
        if self.held(super::keys::Action::PlayerList) && !self.console.open {
            self.draw_tab_list(ui);
        }
        self.chat_ui(ui);
    }

    /// The chat over the hotbar, as Java's unfocused `ChatComponent` draws
    /// it ([`super::console::draw_chat`]): the rows that fit Unfocused
    /// Height (90 pixels of 9-pixel rows by default) up from 40 pixels above
    /// the bottom, on Width's band (332 pixels) of black at Text Background
    /// Opacity, each fading out 10 seconds after it came
    /// ([`super::console::chat_alpha`]), in a LAN game as in a single-player
    /// one (v1.0 gap track 6d; Java's chat options, v1.0 final F6). Debug
    /// feedback starts with Java's yellow, bold `debug.prefix` (v1.0 gap
    /// track 6c, Java's `showDebugChat`).
    pub(super) fn chat_ui(&self, ui: &mut crate::render::ui::Ui) {
        if self.console.open || self.menu.is_open() || self.inventory_open {
            return;
        }
        let rows = super::console::chat_rows(&self.console, &self.settings.chat, &|k| self.settings.keys.key_name(k));
        let view = super::console::ChatView {
            focused: false,
            scroll: 0,
            new_since_scroll: false,
            queued: self.console.queue.len(),
        };
        super::console::draw_chat(ui, &self.settings, &rows, &view);
    }
}

/// A raid bar for a LAN snapshot: `[title code, progress]`, or null.
fn raid_bar_json(bar: Option<voxelcraft::entity::raid::Bar>) -> Value {
    bar.map_or(Value::Null, |b| json!([b.title.code(), r3(f64::from(b.progress))]))
}

/// The raid bar a snapshot carries; an older host sends none.
fn raid_bar_from(v: &Value) -> Option<voxelcraft::entity::raid::Bar> {
    let code = v.get(0)?.as_i64()?;
    let progress = v.get(1)?.as_f64()?.clamp(0.0, 1.0) as f32;
    Some(voxelcraft::entity::raid::Bar { progress, title: voxelcraft::entity::raid::BarTitle::from_code(code) })
}

/// Java's `debug.prefix`, which `KeyboardHandler.debugFeedbackComponent`
/// puts before debug feedback.
pub(super) const DEBUG_PREFIX: &str = "[Debug]:";

/// v1.8 Track 5: debug feedback as `KeyboardHandler.debugFeedbackComponent`
/// builds it: the prefix in yellow and bold, a space, then the message.
pub(super) fn debug_line(message: &str) -> voxelcraft::text::Text {
    let mut line = voxelcraft::text::Text::styled(
        DEBUG_PREFIX,
        voxelcraft::text::Style::color(voxelcraft::text::YELLOW).with_bold(true),
    );
    line.push(" ", &voxelcraft::text::EMPTY);
    line.push(message, &voxelcraft::text::EMPTY);
    line
}

/// v1.8 Track 5: `multiplayer.player.joined` or `.left` as
/// `PlayerList.placeNewPlayer` and `ServerGamePacketListenerImpl.removePlayerFromWorld`
/// send them: in yellow, around the player's display name.
pub(super) fn presence_line(
    board: &voxelcraft::scoreboard::Scoreboard,
    name: &str,
    template: &str,
) -> voxelcraft::text::Text {
    let who = voxelcraft::commands::player_display(board, name);
    voxelcraft::text::Text::translate(template, &[who], &voxelcraft::text::Style::color(voxelcraft::text::YELLOW))
}

/// A player on the desktop host: the host itself, or a controller or LAN
/// player by agent profile name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum PlayerRef {
    Host,
    /// A controller or LAN player, by agent profile name.
    Agent(String),
}

impl Game {
    /// v1.14 Track 19, second review: whose hands hold leads in `view`'s
    /// picture, `alpha` of the way through the tick: before the viewer's own
    /// eyes in first person, at everyone else's hip.
    pub(super) fn ropers(
        &self,
        view: &PlayerRef,
        first_person: bool,
        alpha: f64,
    ) -> Vec<voxelcraft::entity::leash::hold::Roper> {
        use voxelcraft::entity::{PlayerId, leash::hold::Roper};
        // A guest's own session has no number of its own.
        let me = &self.session;
        let id = if self.lan.client.is_some() { PlayerId(self.lan.id) } else { me.id };
        let eye = voxelcraft::simulation::interpolated_eye(self.previous_eye, me.player.eye(), alpha);
        let feet = eye - (me.player.eye() - me.player.pos);
        let eyes = |who: &PlayerRef| first_person && who == view;
        let own = Roper::new(id, &me.player, feet, self.settings.left_handed, eyes(&PlayerRef::Host))
            .burning(me.vitals.burning());
        let others = self.agents.players.iter().filter(|(_, b)| b.active).map(|(name, b)| {
            let (s, own) = (&b.agent.session, eyes(&PlayerRef::Agent(name.clone())));
            Roper::new(b.id, &s.player, b.agent.previous_pos.lerp(s.player.pos, alpha), b.look.1, own)
                .burning(s.vitals.burning())
        });
        self.host_present().then_some(own).into_iter().chain(others).collect()
    }

    pub(super) fn player(&self, who: &PlayerRef) -> Option<&voxelcraft::session::PlayerSession> {
        match who {
            PlayerRef::Host => Some(&self.session),
            PlayerRef::Agent(name) => self.agents.players.get(name).map(|b| &b.agent.session),
        }
    }

    /// All living players in this level. The keyboard player's session
    /// remains in Game while a different level is swapped in or the
    /// credits are rolling, but their body cannot be hit there.
    fn combat_players(&self) -> impl Iterator<Item = (PlayerRef, &voxelcraft::session::PlayerSession)> {
        let host = self.host_present().then_some((PlayerRef::Host, &self.session));
        let agents = self
            .agents
            .players
            .iter()
            .filter(|(_, b)| b.active)
            .map(|(name, b)| (PlayerRef::Agent(name.clone()), &b.agent.session));
        host.into_iter().chain(agents).filter(|(_, s)| !s.vitals.is_dead())
    }

    /// v1.0 round 2 R1: `MaceItem.knockback` and Wind Burst's blast on the
    /// players around a smash by `attacker` (the session already pushed the
    /// attacker and the mobs): not the attacker or the player struck, not
    /// spectators, the dead or creative players flying.
    pub(super) fn smash_players(
        &mut self,
        attacker: crate::entity::PlayerId,
        smash: &voxelcraft::session::combat::Smash,
    ) {
        use voxelcraft::weapons::mace;
        let (players, world) = self.level_sessions_mut();
        for s in players {
            let flying = s.mode.is_creative() && s.player.flying;
            if s.id == attacker || s.vitals.is_dead() || s.mode == GameMode::Spectator || flying {
                continue;
            }
            if let Some((centre, heavy)) = smash.knockback
                && smash.target_player != Some(s.id)
                && let Some(push) = mace::smash_push(centre, s.player.pos, heavy, f64::from(s.knockback_resistance()))
            {
                s.player.vel += push * knockback::TICK_RATE;
            }
            if let Some(center) = smash.wind_burst {
                let (min, max) = s.player.collision_shape().aabb(s.player.pos);
                let seen = voxelcraft::world::explosion::seen_percent(world, center, min, max);
                let resistance = s.explosion_knockback_resistance();
                if let Some(push) =
                    mace::wind_burst_push(center, s.player.pos, s.player.eye(), seen, smash.wind_multiplier, resistance)
                {
                    s.player.vel += push * knockback::TICK_RATE;
                }
            }
        }
    }

    /// Both the attacker and the targets must be in combat in this level.
    fn spear_attacker(&self, who: &PlayerRef) -> Option<&voxelcraft::session::PlayerSession> {
        if self.lan.host.is_none() || !self.lan.pvp {
            return None;
        }
        let s = match who {
            PlayerRef::Host => self.host_present().then_some(&self.session)?,
            PlayerRef::Agent(name) => &self.agents.players.get(name).filter(|b| b.active)?.agent.session,
        };
        (s.mode.can_interact() && !s.vitals.is_dead() && s.sleeping.is_none()).then_some(s)
    }

    /// Both kinds of spear attack use `PiercingWeapon.canHitEntity`. Exclude
    /// allies with friendly fire off and fellow riders before contact cooldowns.
    fn spear_targets(
        &self,
        attacker: &voxelcraft::session::PlayerSession,
        from: DVec3,
        span: DVec3,
        margin: f64,
    ) -> impl Iterator<Item = (PlayerRef, &voxelcraft::session::PlayerSession)> {
        let id = attacker.id;
        let vehicle = attacker.player.vehicle.map(|v| {
            let roots = self.mobs.entities.vehicle_roots();
            (roots.root(v), roots)
        });
        self.combat_players().filter(move |(who, s)| {
            let (min, max) = s.player.collision_shape().aabb(s.player.pos);
            s.id != id
                && s.mode != GameMode::Spectator
                && vehicle.as_ref().is_none_or(|(root, roots)| s.player.vehicle.is_none_or(|v| roots.root(v) != *root))
                && voxelcraft::weapons::spear::stab_hits(&self.world, from, span, min, max, margin)
                && self.teams_allow_hit(who, id)
        })
    }

    /// Java 26.4.1 `Player.stabAttack` calls `causeExtraKnockback` even
    /// when damage was blocked or on cooldown. Each facing push acts on
    /// the motion left by the last one, with the target's own resistance.
    fn spear_pushes(&mut self, attacker: &PlayerRef, target: &PlayerRef, yaw: f32, strengths: [f32; 2]) {
        let pushes = strengths.map(|k| (k > 0.0).then(|| knockback::Push::facing(f64::from(k), yaw)));
        let entities = &mut self.mobs.entities;
        let jitter = &mut || f64::from(entities.roll_range(0.0, 1.0));
        match target {
            PlayerRef::Host => self.session.shoved(pushes, jitter),
            PlayerRef::Agent(name) => {
                if let Some(b) = self.agents.players.get_mut(name) {
                    b.agent.session.shoved(pushes, jitter);
                }
            }
        }
        if let PlayerRef::Agent(name) = attacker {
            self.stop_sprint(name);
        }
    }

    /// Complete this press or charge tick before the next input can swap
    /// the stack. An empty slot is legitimate only if this attack broke it.
    pub(super) fn finish_spear(
        &mut self,
        attacker: &PlayerRef,
        spear: super::hands::Spear,
    ) -> Option<super::hands::Request> {
        use super::hands::Spear;
        use voxelcraft::weapons::Cue;
        let (slot, item, broke) = match &spear {
            Spear::Jab(r) => (r.slot, r.item, r.broken),
            Spear::Charge(r) => (r.slot, r.item, r.broken),
        };
        if self.player(attacker)?.inventory.get(slot).map(|s| s.item) != (!broke).then_some(item) {
            return None;
        }
        let broken = match spear {
            Spear::Jab(reach) => {
                let (hit, mut broken) = self.stab_players(attacker, &reach);
                let me = self.player_mut(attacker)?;
                let lunge = me.finish_jab(slot, &mut broken);
                let cue = (reach.hit || hit).then(|| Cue::spear(item, false, true));
                super::hands::jab_sounds(&mut self.audio, reach.origin, Cue::spear(item, false, false), cue, lunge);
                broken
            }
            Spear::Charge(reach) => self.charge_players(attacker, &reach),
        }?;
        let session = match attacker {
            PlayerRef::Host => &self.session,
            PlayerRef::Agent(name) => &self.agents.players.get(name)?.agent.session,
        };
        Some(super::hands::broken_tool(session, broken, &mut self.world, &mut self.audio))
    }

    /// Resolve a Java 26.4.1 `Player.stabAttack` contact unless a mod
    /// vetoes it. Return whether it affected the target and the Thorns
    /// to apply after the facing pushes slow the attacker.
    fn apply_player_stab(
        &mut self,
        attacker: &PlayerRef,
        by: crate::entity::PlayerId,
        target: &PlayerRef,
        slot: usize,
        from: (DVec3, f32),
        stab: voxelcraft::session::combat::PlayerStab,
    ) -> Option<(bool, [u8; 4])> {
        if self.mods_refuse_attack(by, target, slot) {
            return None;
        }
        let victim = self.player(target)?;
        let (id, health) = (victim.id, victim.vitals.health);
        let hurt = if let Some(amount) = stab.damage {
            let hits = victim.vitals.hits_landed();
            let fresh = victim.vitals.cooling_down().is_none();
            let check = victim.vitals.begin_hurt_check();
            // ItemStack.getDamageSource reads the live hand. If an earlier
            // target broke this spear, the empty hand uses player_attack.
            let cause =
                if self.player(attacker)?.inventory.get(slot).is_some_and(|s| voxelcraft::weapons::is_spear(s.item)) {
                    Cause::PLAYER_SPEAR
                } else {
                    Cause::PLAYER_ATTACK
                };
            let (_, thorns, taken) = self.hurt_player_ref(target, amount, (from.0, from.1, 0.), cause, by)?;
            let vitals = &self.player(target)?.vitals;
            if !taken && vitals.mod_refused_player_hit(check) {
                return None;
            }
            // A shield's zero-damage window credits the attacker but
            // hurtServer returns false. Full Resistance still returns true.
            let landed = taken || vitals.hits_landed() != hits;
            if landed || (fresh && vitals.cooling_down() == Some(0.)) {
                self.mobs.entities.note_player_hurt_by_player(id, by);
            }
            landed.then_some(thorns)
        } else {
            None
        };
        let knocked = stab.pushes[0] > 0.0;
        if knocked {
            self.spear_pushes(attacker, target, from.1, stab.pushes);
        }
        let dismounted = stab.dismount
            && voxelcraft::datapack::game_tags::spear_dismounts_player()
            && self.dismount_player_ref(target);
        let Some(thorns) = hurt else { return Some((knocked || dismounted, [0; 4])) };
        let victim = self.player_mut(target)?;
        if stab.fire > 0. {
            victim.vitals.ignite(stab.fire);
        }
        // Player.damageStatsAndHearts uses health lost, after absorption,
        // at the victim's position after stopRiding.
        let dealt = health - victim.vitals.health;
        let middle = victim.player.pos + DVec3::Y * (victim.player.collision_shape().height * 0.5);
        self.player_mut(attacker)?.stats.add(Custom::DamageDealt, (dealt * 10.).round() as u32);
        self.mobs.entities.particles.extend(crate::particles::damage_hearts(middle, dealt));
        Some((true, thorns))
    }

    /// A jab reaches every eligible player along its segment. Even a
    /// shielded stab runs its facing pushes and counts for the one hit cue.
    fn stab_players(
        &mut self,
        attacker: &PlayerRef,
        reach: &voxelcraft::session::combat::JabReach,
    ) -> (bool, Option<Item>) {
        let Some(me) = self.spear_attacker(attacker) else { return (false, None) };
        let attacker_id = me.id;
        let struck: Vec<_> = self.spear_targets(me, reach.from, reach.span, reach.margin).map(|(who, _)| who).collect();
        let (mut hit, mut broken) = (false, None);
        for who in struck {
            let Some(me) = self.player(attacker) else { break };
            let stab = me.jab_contact(reach);
            let from = (reach.origin, reach.yaw);
            let Some((true, thorns)) = self.apply_player_stab(attacker, attacker_id, &who, reach.slot, from, stab)
            else {
                continue;
            };
            hit = true;
            if let Some(me) = self.player_mut(attacker) {
                broken = me.jab_landed(reach, stab.pushes).or(broken);
            }
            self.player_thorns(attacker, &who, thorns);
        }
        (hit, broken)
    }

    /// `KineticWeapon.damageEntities` uses the attacker's initial speed
    /// throughout, and the target's own speed for each contact. Resolve
    /// each eligible player at most once per contact cooldown.
    fn charge_players(
        &mut self,
        attacker: &PlayerRef,
        reach: &voxelcraft::session::combat::ChargeReach,
    ) -> Option<Item> {
        let me = self.spear_attacker(attacker)?;
        let attacker_id = me.id;
        let mut broken = None;
        let mut struck: Vec<(PlayerRef, crate::entity::PlayerId, DVec3, f64)> = self
            .spear_targets(me, reach.from, reach.span, reach.margin)
            .map(|(who, s)| {
                let motion = s.motion(&self.mobs.entities);
                (who, s.id, motion, s.player.pos.distance_squared(reach.from))
            })
            .collect();
        if struck.is_empty() {
            return None;
        }
        struck.sort_by(|a, b| a.3.total_cmp(&b.3));
        let mut affected = false;
        for (who, id, motion, _) in struck {
            let Some(stab) = self.player_mut(attacker).and_then(|s| s.charge_contact(reach, id, motion)) else {
                continue;
            };
            let from = (reach.origin, reach.yaw);
            let Some((landed, thorns)) = self.apply_player_stab(attacker, attacker_id, &who, reach.slot, from, stab)
            else {
                continue;
            };
            let Some(me) = self.player_mut(attacker) else { break };
            me.accept_charge_contact(id);
            if landed {
                affected = true;
                let (cue, broke) = me.charge_landed(reach, stab.pushes);
                broken = broke.or(broken);
                if let Some(cue) = cue {
                    super::items::weapon_sound(&mut self.audio, cue, reach.origin);
                }
                self.player_thorns(attacker, &who, thorns);
            }
        }
        if let Some(me) = self.player_mut(attacker) {
            me.finish_charge_contacts(affected);
        }
        broken
    }

    /// v1.1 Track 3: `stopRiding` for a player a charge's contact
    /// dismounted, as a mob's spear contact does (`PlayerDismount`).
    fn dismount_player_ref(&mut self, who: &PlayerRef) -> bool {
        let Some(s) = self.player_mut(who) else { return false };
        if s.player.vehicle.take().is_none() {
            return false;
        }
        let id = s.id;
        if let Some(pos) = self.mobs.entities.dismount(&self.world, id)
            && let Some(s) = self.player_mut(who)
        {
            // ServerPlayer.teleportTo uses Relative.DELTA on dismount.
            let motion = s.player.vel;
            s.set_down(pos);
            s.player.vel = motion;
        }
        true
    }

    /// v1.0 round 2 R1: a LAN PvP mace hit's aftermath, by the session's
    /// `mace_aftermath`, then its sound, Wind Burst's blocks and the other
    /// players' knockback.
    fn lan_mace_aftermath(
        &mut self,
        attacker: &PlayerRef,
        target: &PlayerRef,
        fall: f64,
        enchants: voxelcraft::enchant::Enchants,
    ) {
        use voxelcraft::session::combat::MaceTarget;
        let Some((id, pos, on_ground)) = self.player(target).map(|s| (s.id, s.player.pos, s.player.on_ground)) else {
            return;
        };
        let session = match attacker {
            PlayerRef::Host => &mut self.session,
            PlayerRef::Agent(name) => match self.agents.players.get_mut(name) {
                Some(b) => &mut b.agent.session,
                None => return,
            },
        };
        let from = session.id;
        let target = MaceTarget::Player(id);
        let Some(smash) =
            session.mace_aftermath(target, pos, on_ground, fall, enchants, &self.world, &mut self.mobs.entities)
        else {
            return;
        };
        super::items::weapon_sound(&mut self.audio, smash.cue, smash.at);
        if let Some(center) = smash.wind_burst {
            if smash.cue != voxelcraft::weapons::Cue::WindBurst {
                super::items::weapon_sound(&mut self.audio, voxelcraft::weapons::Cue::WindBurst, center);
            }
            voxelcraft::weapons::mace::wind_burst_blocks(&mut self.world, center);
        }
        self.smash_players(from, &smash);
    }

    fn player_mut(&mut self, who: &PlayerRef) -> Option<&mut voxelcraft::session::PlayerSession> {
        match who {
            PlayerRef::Host => Some(&mut self.session),
            PlayerRef::Agent(name) => self.agents.players.get_mut(name).map(|b| &mut b.agent.session),
        }
    }

    /// The other player under `attacker`'s crosshair, in reach and in front
    /// of any block or mob, when the host allows PvP.
    pub(super) fn lan_player_target(&self, attacker: &PlayerRef) -> Option<PlayerRef> {
        if self.lan.host.is_none() || !self.lan.pvp {
            return None;
        }
        let me = self.player(attacker)?;
        let (eye, dir) = (me.player.eye(), me.player.forward().as_dvec3());
        let slot = match attacker {
            PlayerRef::Host => self.body.actions.selected,
            PlayerRef::Agent(name) => self.agents.players.get(name)?.agent.selected,
        };
        let mut reach = me.crosshair_with(&self.world, slot).entity_reach;
        if let Some(i) = me.interaction_target_with(&self.world, &self.mobs.entities, slot) {
            let (min, max) = self.mobs.entities.displays[i].placement().aabb;
            if let Some(distance) = crate::physics::ray_aabb(eye, dir, min, max) {
                reach = reach.min(distance);
            }
        }
        for mob in &self.mobs.entities.mobs {
            let (min, max) = mob.shape().aabb(mob.pos);
            if let Some(distance) = crate::physics::ray_aabb(eye, dir, min, max) {
                reach = reach.min(distance);
            }
        }
        self.combat_players()
            .filter(|(who, _)| who != attacker)
            .filter_map(|(who, s)| {
                let p = &s.player;
                let shape = p.collision_shape();
                crate::physics::ray_aabb(
                    eye,
                    dir,
                    p.pos - DVec3::new(shape.half_width, 0.0, shape.half_width),
                    p.pos + DVec3::new(shape.half_width, shape.height, shape.half_width),
                )
                .filter(|d| *d <= reach)
                .map(|d| (d, who))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, who)| who)
    }

    /// Apply armored PvP damage with the source's hurt push followed by
    /// `extra` along the attacker's yaw. Return the target's position,
    /// surviving Thorns levels and whether any damage reached absorption.
    fn hurt_player_ref(
        &mut self,
        target: &PlayerRef,
        amount: f32,
        (source, yaw, extra): (DVec3, f32, f32),
        cause: Cause,
        by: crate::entity::PlayerId,
    ) -> Option<(DVec3, [u8; 4], bool)> {
        // v1.5 Track 2: `canHarmPlayer`: a teammate's hit is refused unless
        // the team allows friendly fire (no push, no Thorns, no sweep).
        if !self.teams_allow_hit(target, by) {
            let s = self.player(target)?;
            return Some((s.player.pos, [0; 4], false));
        }
        // v1.0 gap Track 8f: "was slain by" the attacker, by name.
        let cause = cause.by(Some(crate::entity::trident::Owner::Player(by)));
        let hit = knockback::Hit::melee(source, self.player(target)?.player.pos, yaw, extra);
        // A shield still needs the attack direction when #no_knockback
        // suppresses the damage push and the tilt that comes with it.
        let away = hit.away();
        let hit = if cause.is(DamageTag::NoKnockback) { hit.without_default() } else { hit };
        let landed = match target {
            PlayerRef::Host => {
                let toward = source - self.session.player.pos;
                let landed = self.damage_player_from(amount, cause, Some(toward)) > 0.0;
                if landed {
                    let entities = &mut self.mobs.entities;
                    self.session.knocked_back(&hit, &mut || f64::from(entities.roll_range(0.0, 1.0)));
                }
                landed
            }
            PlayerRef::Agent(name) => {
                let bot = self.agents.players.get_mut(name)?;
                bot.agent.hurt_knocked_from(amount, cause, &hit, away, &mut self.mobs.entities) > 0.0
            }
        };
        let s = self.player(target)?;
        Some((s.player.pos, crate::entity::Target::thorns_of(&s.inventory.armor), landed))
    }

    /// `doPostAttackEffectsWithItemSource` rolls each surviving Thorns piece
    /// once. The reflected hit is damage only, so it cannot trigger Thorns
    /// again. The triggering piece also takes two uses (thorns.json).
    fn player_thorns(&mut self, attacker: &PlayerRef, target: &PlayerRef, levels: [u8; 4]) {
        for (slot, level) in levels.into_iter().enumerate() {
            if level == 0 || !self.mobs.entities.roll_chance(0.15 * f32::from(level)) {
                continue;
            }
            let Some(wearer) = self.player(target) else { return };
            let (by, at) = (wearer.id, wearer.player.pos);
            let back = self.mobs.entities.roll_range(1., 5.);
            self.hurt_player_ref(attacker, back, (at, 0., 0.), Cause::THORNS, by);
            let Some(wearer) = self.player_mut(target) else { return };
            if wearer.mode.is_creative() {
                continue;
            }
            let Some(piece) = &mut wearer.inventory.armor[slot] else { continue };
            let Some(max) = piece.durability() else { continue };
            let wear = (0..2).filter(|_| crate::enchant::wears(piece.enchants, true, crate::enchant::roll())).count();
            piece.damage = piece.damage.saturating_add(wear as u16);
            if piece.damage >= max {
                let item = piece.item;
                wearer.inventory.armor[slot] = None;
                wearer.record(voxelcraft::session::events::PlayerEvent::Broke(item));
                self.audio.play_event(voxelcraft::event_cues::Cue::ItemBreak, Some(at), None);
            }
        }
    }

    /// v1.0 second gap round R3: the players a sweep round a mob or vehicle
    /// reaches (`doSweepAttack` takes every `LivingEntity` round the struck
    /// box): with PvP on, every other living player whose box meets
    /// `target_box` grown by (1, 0.25, 1) within three blocks of the
    /// attacker takes the swept hit with its two pushes, as in
    /// [`Game::attack_lan_player`].
    pub(super) fn sweep_lan_players(
        &mut self,
        attacker: &PlayerRef,
        target_box: (DVec3, DVec3),
        strength: f32,
        held: Option<crate::inventory::Stack>,
    ) {
        if self.lan.host.is_none() || !self.lan.pvp {
            return;
        }
        let Some(me) = self.player(attacker) else { return };
        let (attacker_pos, yaw, attacker_id) = (me.player.pos, knockback::java_yaw_degrees(me.player.yaw), me.id);
        let base = me.attack_damage(held) * (0.2 + strength * strength * 0.8);
        let enchants = held.map_or(Default::default(), |s| s.active_enchants());
        let bonus = crate::enchant::damage_bonus(enchants, crate::enchant::Creature::Other);
        let level = u32::from(enchants.level(crate::enchant::Enchantment::SweepingEdge));
        let ratio = me.sweep_ratio(held);
        let swept = match ratio {
            Some(ratio) => knockback::sweep_damage_at(base, ratio, bonus, strength),
            None => knockback::sweep_damage(base, level, bonus, strength),
        };
        let near: Vec<PlayerRef> = self
            .combat_players()
            // v1.5 Track 2: `doSweepAttack` passes over the attacker's allies.
            .filter(|(who, _)| !self.allied_refs(who, attacker))
            .filter(|(who, s)| {
                let p = &s.player;
                who != attacker
                    && knockback::in_sweep_box(target_box, p.collision_shape().aabb(p.pos))
                    && p.pos.distance_squared(attacker_pos) < knockback::SWEEP_RANGE_SQR
            })
            .map(|(who, _)| who)
            .collect();
        for other in near {
            let push = (attacker_pos, yaw, knockback::SWEEP_STRENGTH as f32);
            self.hurt_player_ref(&other, swept, push, Cause::PLAYER_ATTACK, attacker_id);
        }
    }

    /// Java's player melee against another player: the attack-strength charge
    /// scales damage; strong hits allow criticals while falling, sprint
    /// knockback and sword sweeps. Enchantment bonuses, Knockback, Fire Aspect
    /// and Thorns apply. Returns whether a player was hit.
    pub(super) fn attack_lan_player(&mut self, attacker: &PlayerRef, slot: usize, sprint: bool) -> bool {
        let Some(target) = self.lan_player_target(attacker) else {
            return false;
        };
        let Some(me) = self.player_mut(attacker) else { return false };
        // `Minecraft.startAttack` always dispatches a spear to the piercing
        // attack, even with a player under the ordinary melee crosshair.
        if me.inventory.get(slot).is_some_and(|s| voxelcraft::weapons::is_spear(s.item))
            || me.cannot_attack_with(slot, 5)
        {
            return false;
        }
        // v1.13 Track 5: a mod can refuse the attack before anything changes.
        let by = me.id;
        if self.mods_refuse_attack(by, &target, slot) {
            return true;
        }
        let Some(me) = self.player_mut(attacker) else { return false };
        let strength = me.attack_strength(slot, 0.5);
        me.reset_attack_strength();
        let strong = strength > 0.9;
        let held = me.inventory.get(slot);
        let enchants = held.map_or(Default::default(), |s| s.active_enchants());
        let p = &me.player;
        let critical = strong && me.can_critical_attack(true, sprint);
        let base = me.attack_damage(held) * (0.2 + strength * strength * 0.8);
        let enchant_bonus = crate::enchant::damage_bonus(enchants, crate::enchant::Creature::Other);
        // v1.0 round 2 R1: a mace's smash (`getAttackDamageBonus`) joins
        // after the charge scaling and before the critical multiplier, as
        // against mobs.
        let mace = held.is_some_and(|s| s.item == voxelcraft::weapons::MACE);
        let fall = me.vitals.fall_distance(p.pos.y);
        let smash_bonus = if mace { voxelcraft::weapons::mace::smash_bonus(fall, false, enchants) } else { 0.0 };
        let damage = (base + smash_bonus) * if critical { 1.5 } else { 1.0 } + enchant_bonus * strength;
        let (knock_level, fire) = crate::mining::weapon_extras(held);
        let sprint_knockback = sprint && strong;
        let extra = knockback::attack_strength(me.attack_knockback(), u32::from(knock_level), sprint_knockback);
        let sword = held.and_then(|s| s.item.as_tool()).is_some_and(|(k, _)| k == crate::item::ToolKind::Sword);
        let (speed_level, slowness_level) = me.vitals.effects.movement_speed_levels();
        let speed = knockback::movement_speed(speed_level, slowness_level, sprint);
        let moved_sqr = (p.vel.with_y(0.0) / knockback::TICK_RATE).length_squared();
        let sweep = knockback::sweep_allowed(strong, critical, sprint_knockback, p.on_ground, moved_sqr, speed, sword);
        let attacker_pos = p.pos;
        let yaw = knockback::java_yaw_degrees(p.yaw);
        let survival = me.mode.is_survival();
        let held_item = held.map(|s| s.item);
        // An axe hit that a raised shield blocks disables the shield.
        let disables = held.map_or(0.0, |s| s.disables_blocking_for());
        if let Some(t) = self.player_mut(&target) {
            t.axe_incoming(disables);
        }
        let attacker_id = self.player(attacker).map_or(crate::entity::PlayerId::HOST, |s| s.id);
        // v1.1 Track 3: the mace's Breach lowers the target's armor.
        let breach = if mace { enchants.level(crate::enchant::Enchantment::Breach) } else { 0 };
        let health = self.player(&target).map_or(0.0, |s| s.vitals.health);
        let cause = Cause::PLAYER_ATTACK.with_breach(breach);
        let hurt = self.hurt_player_ref(&target, damage, (attacker_pos, yaw, extra), cause, attacker_id);
        if let Some(t) = self.player_mut(&target) {
            t.axe_incoming(0.0);
            if fire > 0.0 && hurt.is_some_and(|(_, _, landed)| landed) {
                t.vitals.ignite(fire);
            }
        }
        let Some((at, thorns, landed)) = hurt else {
            return true;
        };
        // v1.14 Track 8: the hearts of `Player.damageStatsAndHearts`.
        let dealt = health - self.player(&target).map_or(0.0, |s| s.vitals.health);
        let hearts = crate::particles::damage_hearts(at + DVec3::Y * 0.9, dealt);
        self.mobs.entities.particles.extend(hearts.filter(|_| landed));
        // `Player.attack`: the extra knockback, sweep and post-attack effects
        // (Thorns) follow only a hit `hurtOrSimulate` accepted.
        let (extra, sweep, thorns) = if landed { (extra, sweep, thorns) } else { (0.0, false, [0; 4]) };
        // v1.0 round 2 R1: `MaceItem.hurtEnemy` and Wind Burst after a mace
        // hit on a player: the bounce, the impulse, the area knockback.
        if landed && mace {
            self.lan_mace_aftermath(attacker, &target, fall, enchants);
        }
        // v1.0 gap Track 2g: the target's `lastHurtByMob`, which the foxes
        // that trust it defend against.
        if landed
            && let (Some(victim), Some(by)) = (self.player(&target).map(|s| s.id), self.player(attacker).map(|s| s.id))
        {
            self.mobs.entities.note_player_hurt_by_player(victim, by);
        }
        if extra > 0.0 {
            // `causeExtraKnockback`: the push slows the attacker and stops its sprint.
            if let Some(me) = self.player_mut(attacker) {
                me.player.vel = knockback::slow_attacker(me.player.vel);
                me.player.sprinting = false;
            }
            if let PlayerRef::Agent(name) = attacker {
                self.stop_sprint(name);
            }
        }
        if sweep {
            let level = u32::from(enchants.level(crate::enchant::Enchantment::SweepingEdge));
            let ratio = self.player(attacker).and_then(|s| s.sweep_ratio(held));
            let swept = match ratio {
                Some(ratio) => knockback::sweep_damage_at(base, ratio, enchant_bonus, strength),
                None => knockback::sweep_damage(base, level, enchant_bonus, strength),
            };
            let target_box = self.player(&target).map(|s| s.player.collision_shape().aabb(s.player.pos));
            let near: Vec<PlayerRef> = self
                .combat_players()
                // v1.5 Track 2: `doSweepAttack` passes over the attacker's allies.
                .filter(|(who, _)| !self.allied_refs(who, attacker))
                .filter(|(who, s)| {
                    let p = &s.player;
                    *who != target
                        && who != attacker
                        && target_box.is_some_and(|t| knockback::in_sweep_box(t, p.collision_shape().aabb(p.pos)))
                        && p.pos.distance_squared(attacker_pos) < knockback::SWEEP_RANGE_SQR
                })
                .map(|(who, _)| who)
                .collect();
            for other in near {
                let push = (attacker_pos, yaw, knockback::SWEEP_STRENGTH as f32);
                self.hurt_player_ref(&other, swept, push, Cause::PLAYER_ATTACK, attacker_id);
            }
            // v1.0 second gap round R3: `doSweepAttack` takes every living
            // entity round the struck player, mobs and armor stands too.
            if let (Some(target_box), Some(me)) = (target_box, self.player(attacker)) {
                let sweep = crate::entity::PlayerSweep {
                    held,
                    base,
                    strength,
                    origin: attacker_pos,
                    yaw,
                    owner: attacker_id,
                    ratio,
                };
                let creative = me.mode.is_creative();
                let source = me.event_source();
                self.mobs.entities.player_sweep_as(target_box, None, sweep, creative);
                self.mobs.entities.sweep_stands_by(target_box, attacker_pos, creative, source);
            }
            // `doSweepAttack`'s `sweep_attack` particle one block ahead of
            // the attacker, half its height up.
            let (sin, cos) = knockback::facing_vector(yaw);
            let height = self.player(attacker).map_or(1.8, |s| s.player.collision_shape().height);
            let ahead = DVec3::new(attacker_pos.x - sin, attacker_pos.y + 0.5 * height, attacker_pos.z - cos);
            self.mobs.entities.particles.push(crate::particles::Request::Burst(crate::particles::Burst::new(
                crate::particles::Kind::SweepAttack,
                ahead,
                1,
            )));
        }
        if critical {
            // `ClientboundAnimatePacket.CRITICAL_HIT`: three ticks of them, as
            // about a struck mob.
            let mut burst = crate::particles::Burst::new(crate::particles::Kind::Crit, at + DVec3::Y * 0.9, 32);
            burst.spread = DVec3::new(0.15, 0.45, 0.15);
            self.mobs.entities.particles.push(crate::particles::Request::Tracking(burst));
        }
        // v1.0 second gap round R3: `Player.attack`'s own sounds at the
        // attacker's feet (`nodamage` for a hit the target refused).
        for sound in knockback::attack_sounds(strong, sprint_knockback, critical, sweep, landed) {
            self.mobs.entities.combat_sound(voxelcraft::combat_cues::Cue::attack(sound), attacker_pos);
        }
        self.player_thorns(attacker, &target, thorns);
        if let Some(me) = self.player_mut(attacker) {
            me.count_hit(held);
        }
        let broke = match (survival, held_item, self.player_mut(attacker)) {
            (true, Some(item), Some(me)) => {
                me.vitals.hunger.exhaust(super::survival::EXHAUST_ATTACK);
                me.inventory.wear(slot, held.map_or(0, |s| s.attack_wear())).then_some(item)
            }
            _ => None,
        };
        if let Some(item) = broke {
            match attacker {
                PlayerRef::Host => self.tool_broke(item),
                PlayerRef::Agent(_) => {
                    self.audio.play_event(voxelcraft::event_cues::Cue::ItemBreak, Some(attacker_pos), None)
                }
            }
        }
        true
    }
}

/// Preserve short mouse taps even when movement snapshots are coalesced.
fn button_transitions(mut previous: u8, edges: &[(u8, bool)], latest: u8) -> Vec<(u8, bool)> {
    let mut result = edges.to_vec();
    for &(bit, pressed) in edges {
        if pressed {
            previous |= bit;
        } else {
            previous &= !bit;
        }
    }
    for bit in [8, 16] {
        if previous & bit != latest & bit {
            result.push((bit, latest & bit != 0));
        }
    }
    result
}

/// v1.10 Track 1: what becomes of a guest after one of its packets.
enum PeerFlow {
    Keep,
    /// It leaves, with the reason the connection closes with, if any.
    Leave(Option<&'static str>),
}

/// A guest's share of this tick's sounds, as `[key, x, y, z, gain, low pitch,
/// high pitch, source]`. A raid horn is personal (`Raid.playSound` sends
/// each player its own, positioned for them), so a guest gets only its own
/// raid horns (issue #98), then the host's other sounds in broadcast range.
fn peer_sounds(
    tapped: &[crate::audio::Tapped],
    horns: &[(voxelcraft::entity::PlayerId, DVec3)],
    id: voxelcraft::entity::PlayerId,
    me: DVec3,
    host_pos: DVec3,
) -> Vec<Value> {
    use crate::audio::sounds::Sound;
    let horn = Sound::Raid(voxelcraft::entity::raid::Cue::Horn);
    let own = horns.iter().filter(|(player, _)| *player == id).map(|&(_, at)| {
        json!([horn.key(), at.x, at.y, at.z, 1.0, 1.0, 1.0, crate::audio::SoundSource::Neutral.index()])
    });
    let heard = tapped.iter().filter(|t| t.0 != horn).filter_map(|&(sound, pos, gain, pitch, source, personal)| {
        let movement = matches!(
            sound,
            Sound::Step(_)
                | Sound::Block(_, crate::audio::BlockCue::Step | crate::audio::BlockCue::Fall)
                | Sound::Land
                | Sound::Splash
                | Sound::Swim
        );
        // Positionless sounds are the host's own: only body sounds others would hear.
        let pos = match pos {
            Some(p) => p,
            None if movement || sound == Sound::Hurt => host_pos,
            None => return None,
        };
        // A client hears its own steps locally.
        if movement && pos.distance_squared(me) < 1.0 {
            return None;
        }
        let (lo, hi) = match personal {
            Some(hurt) if hurt.player == id => (hurt.pitch, hurt.pitch),
            Some(hurt) if hurt.lethal => return None,
            _ => pitch,
        };
        // ServerLevel.playSeededSound uses SoundEvent.getRange(volume).
        // Keep the LAN minimum of 64 blocks. The guest resolves the file
        // and its attenuation independently of the host's resource packs.
        let range = f64::from((16.0 * sound.java_loudness()).max(64.0));
        (pos.distance_squared(me) < range * range)
            .then(|| json!([sound.key(), pos.x, pos.y, pos.z, gain, lo, hi, source.index()]))
    });
    own.chain(heard).take(96).collect()
}

/// v1.10 Track 1: guest `peer` (playing `bot`) enters `dimension`'s level:
/// its menu closes as Java's does on a level change, what it had been sent
/// is forgotten, and it is sent that level's `Welcome`.
fn welcome_peer(peer: &mut Peer, bot: &mut super::agents::Bot, generator: &Generator, dimension: Dimension) {
    peer.forget_menu();
    peer.dimension = dimension;
    peer.elder_curse = peer.elder_curse.filter(|(level, _)| *level == dimension);
    peer.sent.clear();
    peer.looked.clear();
    peer.wood_sent = None;
    peer.pots_sent = None;
    peer.fires_sent = None;
    peer.cages_sent = None;
    peer.border_sent = None;
    peer.biomes_sent = None;
    peer.send(Packet::welcome(generator, dimension, bot.id.0));
}

#[cfg(test)]
mod seam_tests;
#[cfg(test)]
mod spectator_tests;
#[cfg(test)]
mod structure_tests;
#[cfg(test)]
mod view_tests;
#[cfg(test)]
mod workstation_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use voxelcraft::content::item_use::UseAnimation;

    fn temp_saves_dir() -> (PathBuf, PathBuf) {
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let root = std::env::temp_dir().join(format!("voxelcraft-lan-profile-{}-{nonce}", std::process::id()));
        (root.clone(), root.join("saves"))
    }

    #[test]
    fn a_fresh_local_profile_is_saved_and_reused() {
        let (root, saves) = temp_saves_dir();
        assert!(!saves.exists());
        let name = local_profile(&saves);
        assert!(name.starts_with("Player_"));
        assert!(voxelcraft::control::valid_name(&name));
        assert_eq!(std::fs::read_to_string(root.join("lan-profile.txt")).unwrap(), name);
        assert_eq!(local_profile(&saves), name);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn saved_profile_is_reused_and_invalid_profile_is_replaced() {
        let (root, saves) = temp_saves_dir();
        save_lan_profile(&saves, "Bo");
        assert_eq!(local_profile(&saves), "Bo");

        std::fs::write(root.join("lan-profile.txt"), "bad name!").unwrap();
        let name = local_profile(&saves);
        assert!(name.starts_with("Player_"));
        assert!(voxelcraft::control::valid_name(&name));
        assert_eq!(std::fs::read_to_string(root.join("lan-profile.txt")).unwrap(), name);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// v1.8 Track 6: the host's `/attribute` changes ride in the guest's own
    /// state, so the guest's predicted movement uses its changed speed,
    /// jump and step height at once; older states (none) reset them.
    #[test]
    fn a_guest_moves_with_its_changed_attributes() {
        use crate::entity::attributes::{Modifier, Operation, by_id};
        let mut host = Agent::new(glam::DVec3::new(0.5, 80.0, 0.5));
        let a = &mut host.session.vitals.attributes;
        a.set_base(by_id("jump_strength").unwrap(), 0.84);
        a.set_base(by_id("step_height").unwrap(), 1.0);
        let fast = Modifier { id: "minecraft:fast".into(), amount: 1.0, operation: Operation::AddMultipliedTotal };
        a.add_modifier(by_id("movement_speed").unwrap(), fast);
        host.session.sync_attributes();
        let snapshot = state(&host, "Bo");
        let mut guest = Agent::new(glam::DVec3::new(0.5, 80.0, 0.5));
        apply(&mut guest, &snapshot);
        let attrs = guest.session.player.attrs;
        assert_eq!((attrs.jump_strength, attrs.step_height), (Some(0.84), Some(1.0)));
        assert_eq!(guest.session.player.speed_attribute, host.session.player.speed_attribute);
        assert_eq!(guest.session.player.movement_speed(), 2.0 * host_default_speed());
        // A host that sends none (an older one, or a reset) clears them.
        let mut plain = snapshot.clone();
        plain["attributes"] = Value::Null;
        apply(&mut guest, &plain);
        assert_eq!(guest.session.player.attrs, Default::default());
        assert_eq!(guest.session.player.speed_attribute, None);
    }

    fn host_default_speed() -> f32 {
        Agent::new(glam::DVec3::ZERO).session.player.movement_speed()
    }

    /// v1.8 Track 5: join and leave lines are yellow around the player's
    /// display name, which keeps its team colour and its hover; the F3
    /// prefix is yellow and bold.
    #[test]
    fn presence_and_debug_lines_have_javas_styles() {
        use voxelcraft::text::{RED, YELLOW};
        let mut board = voxelcraft::scoreboard::Scoreboard::default();
        let line = presence_line(&board, "Ada", "%s joined the game");
        assert_eq!(line.as_str(), "Ada joined the game");
        assert_eq!(line.style_at(0).color, Some(YELLOW));
        assert!(line.style_at(0).hover.is_some(), "the name shows the player");
        assert_eq!(line.style_at(5).color, Some(YELLOW));
        board.add_team("red").color = Some(voxelcraft::scoreboard::TeamColor::Red);
        board.join("Ada", "red");
        let line = presence_line(&board, "Ada", "%s left the game");
        assert_eq!(line.style_at(0).color, Some(RED));
        assert_eq!(line.style_at(4).color, Some(YELLOW));
        let debug = debug_line("Hitboxes: shown");
        assert_eq!(debug.as_str(), "[Debug]: Hitboxes: shown");
        assert!(debug.style_at(0).is_bold() && !debug.style_at(9).is_bold());
    }

    /// v1.0 R17c: a guest's Skin Customization and Main Hand reach the
    /// host whole, and nothing else reads as them.
    #[test]
    fn client_info_carries_the_parts_and_main_hand() {
        let look = (ModelParts(0b101_0101), true);
        assert_eq!(parse_client_info(&client_info(look)), Some(look));
        assert_eq!(parse_client_info("client_info 127 right"), Some((ModelParts::ALL, false)));
        assert_eq!(parse_client_info("client_info 255 right"), Some((ModelParts::ALL, false)));
        assert_eq!(parse_client_info("client_info 3 middle"), None);
        assert_eq!(parse_client_info("client_info 3 left x"), None);
        assert_eq!(parse_client_info("view 8"), None);
    }

    /// v1.0 final F6: the raid bar reaches a LAN guest with its title and
    /// progress; a snapshot without one (no raid, or an older host) clears it.
    #[test]
    fn raid_bar_round_trips_through_a_snapshot() {
        use voxelcraft::entity::raid::{Bar, BarTitle};
        for title in [BarTitle::Raid, BarTitle::Remaining(7), BarTitle::Victory, BarTitle::Defeat] {
            let bar = Bar { progress: 0.625, title };
            let v: Value = serde_json::from_str(&raid_bar_json(Some(bar)).to_string()).unwrap();
            assert_eq!(raid_bar_from(&v), Some(bar));
        }
        assert_eq!(raid_bar_from(&raid_bar_json(None)), None);
        assert_eq!(raid_bar_from(&json!({})["raid_bar"]), None);
    }

    /// Issue #98: a LAN guest hears the raid horn played for it, at its own
    /// position, once, whether or not the host heard one.
    #[test]
    fn raid_horns_reach_their_own_guest_once() {
        use crate::audio::{SoundSource, sounds::Sound};
        use voxelcraft::entity::PlayerId;
        let horn = Sound::Raid(voxelcraft::entity::raid::Cue::Horn);
        let heard = |sounds: Vec<Value>| -> Vec<DVec3> {
            sounds
                .iter()
                .filter(|s| s[0] == json!(horn.key()))
                .map(|s| DVec3::new(s[1].as_f64().unwrap(), s[2].as_f64().unwrap(), s[3].as_f64().unwrap()))
                .collect()
        };
        let (guest, other) = (PlayerId(2), PlayerId(3));
        let me = DVec3::new(0.5, 64.0, 0.5);
        let mine = DVec3::new(13.5, 64.0, 0.5);
        // The host is 150 blocks away and outside the raid: it played no horn.
        let far = DVec3::new(150.5, 64.0, 0.5);
        assert_eq!(heard(peer_sounds(&[], &[(guest, mine)], guest, me, far)), [mine]);
        // The host played its own horn beside the guest: the guest still
        // hears only its own, and another guest only theirs.
        let near = DVec3::new(4.5, 64.0, 0.5);
        let tapped = [(horn, Some(DVec3::new(17.5, 64.0, 0.5)), 1.0, (1.0, 1.0), SoundSource::Neutral, None)];
        let theirs = DVec3::new(0.5, 64.0, 13.5);
        let horns = [(guest, mine), (other, theirs)];
        assert_eq!(heard(peer_sounds(&tapped, &horns, guest, me, near)), [mine]);
        assert_eq!(heard(peer_sounds(&tapped, &horns, other, me, near)), [theirs]);
        // Other sounds still reach a guest in range.
        let hurt = [(Sound::Hurt, Some(near), 1.0, (1.0, 1.0), SoundSource::Neutral, None)];
        assert_eq!(peer_sounds(&hurt, &[], guest, me, near).len(), 1);
    }

    #[test]
    fn a_hurt_pitch_belongs_to_the_injured_player_even_at_the_same_position() {
        use crate::audio::{HurtPitch, Sound, SoundSource};
        use crate::entity::PlayerId;
        use voxelcraft::event_cues::Cue;

        let (guest, other) = (PlayerId(2), PlayerId(3));
        let at = DVec3::new(0.5, 64.0, 0.5);
        let cry = Sound::Event(Cue::PlayerHurtOnFire);
        let hit = HurtPitch { player: guest, pitch: 0.875, lethal: false };
        let tapped = [
            (cry, Some(at), 1.0, (1.0, 1.0), SoundSource::Players, Some(hit)),
            (Sound::Event(Cue::RespawnAnchorDeplete), None, 1.0, (1.0, 1.0), SoundSource::Blocks, None),
        ];
        for (player, pitch) in [(guest, 0.875), (other, 1.0)] {
            let heard = peer_sounds(&tapped, &[], player, at, at);
            let expected = json!([cry.key(), at.x, at.y, at.z, 1.0, pitch, pitch, SoundSource::Players.index()]);
            assert_eq!(heard, [expected]);
        }
    }

    /// v1.10 Track 2 (UX-02): the break sounds v1.9 added (fire's
    /// `block.fire.extinguish`, brittle ice and the other blocks lost to
    /// support or fluid, queued by `World::destroy_effects` and played in
    /// `play_crafter_events`) go through `Audio::block_break`, whose tap
    /// hands them to every guest within 64 blocks; the guest decodes the
    /// same sound, volume and pitch.
    #[test]
    fn v1_9_break_sounds_reach_guests() {
        use crate::audio::{BlockCue, SoundSource, block_sounds, sounds::Sound};
        let me = DVec3::new(0.5, 64.0, 0.5);
        let at = DVec3::new(10.5, 64.5, 0.5);
        for block in [Block::FIRE, voxelcraft::world::ice_blocks::BRITTLE_ICE] {
            let (sound, volume, pitch) = block_sounds::play(block, BlockCue::Break).unwrap();
            let tapped = [(sound, Some(at), volume, (pitch, pitch), SoundSource::Blocks, None)];
            let sent = peer_sounds(&tapped, &[], voxelcraft::entity::PlayerId(2), me, me);
            assert_eq!(sent.len(), 1, "{block:?}");
            let key = sent[0][0].as_u64().unwrap() as usize;
            assert_eq!(Sound::from_key(key), Some(sound));
            assert_eq!(sent[0][4].as_f64().unwrap() as f32, volume);
            assert_eq!(sent[0][5].as_f64().unwrap() as f32, pitch);
            assert_eq!(sent[0][7], json!(SoundSource::Blocks.index()));
        }
        assert_eq!(
            block_sounds::play(Block::FIRE, BlockCue::Break).map(|s| s.0),
            Some(Sound::Building(crate::audio::building::Cue::FireExtinguish))
        );
    }

    /// v1.0 final Track F4: a goat horn reaches guests to its 256-block
    /// range and a jukebox's song to 64; other sounds stop at 64.
    #[test]
    fn goat_horns_reach_guests_256_blocks_away() {
        use crate::audio::{SoundSource, sounds::Sound};
        let me = DVec3::new(0.5, 64.0, 0.5);
        let host = DVec3::new(200.5, 64.0, 0.5);
        let horn = [(Sound::Horn(2), Some(host), 1.0, (1.0, 1.0), SoundSource::Records, None)];
        let sent = peer_sounds(&horn, &[], voxelcraft::entity::PlayerId(2), me, host);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0][0], json!(Sound::Horn(2).key()));
        let hurt = [(Sound::Hurt, Some(host), 1.0, (1.0, 1.0), SoundSource::Players, None)];
        assert!(peer_sounds(&hurt, &[], voxelcraft::entity::PlayerId(2), me, host).is_empty());
    }

    #[test]
    fn guest_predicts_offhand_food_only_when_the_main_action_passes() {
        use voxelcraft::{
            entity::PlayerId,
            item::{Tier, ToolKind},
            session::PlayerSession,
        };
        let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
        world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let target = IVec3::new(7, 146, 4);
        world.set_block(target, Block::DIRT);
        let input = Input { buttons: 16, ..Input::default() };
        let stone = Item::from_block(Block::STONE);
        let hoe = Item::tool(ToolKind::Hoe, Tier::Iron);
        for (item, riding, cooling, eats) in [
            (stone, false, false, false),
            (stone, true, false, true),
            (Item::SNOWBALL, false, false, false),
            (Item::SNOWBALL, true, false, false),
            (Item::SNOWBALL, false, true, true),
            (Item::GOAT_HORN, false, true, true),
            (hoe, false, false, false),
            (hoe, false, true, true),
            (Item::STICK, false, false, true),
        ] {
            let mut lan = Lan::default();
            let mut session = PlayerSession::new(PlayerId::HOST, DVec3::new(4.5, 145., 4.5));
            session.player.vehicle = riding.then_some(1);
            let main = Stack::new(item, 1);
            session.inventory.slots[0] = Some(main);
            session.inventory.offhand = Some(Stack::new(Item::GOLDEN_APPLE, 1));
            if cooling {
                session.vitals.cooldowns.start(&main, 20);
            }
            let what = format!("{item:?}, riding={riding}, cooling={cooling}");
            let sample = lan.sample_use(&session, &world, &input, true);
            assert_eq!(sample.eating, eats, "press: {what}");
            assert!(!sample.horn && !sample.bundle && !sample.drawing, "{what}");
            session.vitals.cooldowns.tick(1.);
            assert_eq!(lan.sample_use(&session, &world, &input, false).eating, eats, "hold: {what}");
            if cooling {
                assert!(!lan.sample_use(&session, &world, &input, true).eating, "new press: {what}");
            }
            if item == stone && !riding {
                session.player.pitch = 1.;
                assert!(!lan.sample_use(&session, &world, &input, false).eating, "placement still owns the hold");
                assert!(lan.sample_use(&session, &world, &input, true).eating, "a fresh press in air passes");
            }
        }
    }

    #[test]
    fn guest_predicts_offhand_food_only_when_the_trident_passes() {
        use voxelcraft::{
            enchant::Enchantment, entity::PlayerId, inventory::Stack, item::Item, session::PlayerSession,
            weapons::TRIDENT,
        };
        let world = World::new_remote(Arc::new(Generator::new(7)), 2);
        let mut session = PlayerSession::new(PlayerId::HOST, DVec3::new(4.5, 145., 4.5));
        let mut trident = Stack::new(TRIDENT, 1);
        trident.enchants = trident.enchants.with(Enchantment::Riptide, 1);
        session.inventory.slots[0] = Some(trident);
        session.inventory.offhand = Some(Stack::new(Item::BREAD, 1));
        session.vitals.hunger.food = 5.;
        let input = Input { buttons: 16, ..Input::default() };
        let mut lan = Lan::default();
        assert!(lan.sample_use(&session, &world, &input, true).eating);
        session.player.in_water = true;
        assert!(lan.sample_use(&session, &world, &input, false).eating, "a bite keeps its hand in water");
        assert!(!lan.sample_use(&session, &world, &input, true).eating);
        lan.predicted_draw = Some(0);
        session.player.in_water = false;
        let held = lan.sample_use(&session, &world, &input, false);
        assert!(held.drawing && !held.eating, "the draw still owns use on land");
        lan.predicted_draw = None;
        session.player.in_water = true;
        session.vitals.cooldowns.start(&trident, 20);
        assert!(lan.sample_use(&session, &world, &input, true).eating);
        session.vitals.cooldowns.start(&session.inventory.offhand.unwrap(), 20);
        assert!(!lan.sample_use(&session, &world, &input, true).eating);
    }

    #[test]
    fn guest_predicts_a_bundle_only_when_its_hand_can_start_use() {
        use voxelcraft::{
            content::bundle::BUNDLE, enchant::Enchantment, entity::PlayerId, inventory::Stack, item::Item,
            session::PlayerSession, weapons::TRIDENT,
        };
        let world = World::new_remote(Arc::new(Generator::new(7)), 2);
        let mut session = PlayerSession::new(PlayerId::HOST, DVec3::new(4.5, 145., 4.5));
        let bundle = Stack::new(BUNDLE, 1);
        let mut trident = Stack::new(TRIDENT, 1);
        trident.enchants = trident.enchants.with(Enchantment::Riptide, 1);
        let input = Input { buttons: 16, ..Input::default() };
        let mut lan = Lan::default();
        session.inventory.offhand = Some(bundle);
        session.inventory.slots[0] = Some(Stack::new(Item::STICK, 1));
        assert!(lan.sample_use(&session, &world, &input, true).bundle);
        session.inventory.slots[0] = Some(Stack::new(Item::SNOWBALL, 1));
        assert!(!lan.sample_use(&session, &world, &input, true).bundle);
        session.inventory.slots[0] = Some(trident);
        assert!(lan.sample_use(&session, &world, &input, true).bundle);
        session.player.in_water = true;
        assert!(!lan.sample_use(&session, &world, &input, true).bundle);
        session.vitals.cooldowns.start(&trident, 20);
        assert!(lan.sample_use(&session, &world, &input, true).bundle);
        session.vitals.cooldowns.tick(1.);
        assert!(lan.sample_use(&session, &world, &input, false).bundle);
        assert!(!lan.sample_use(&session, &world, &input, true).bundle);
        session.inventory.slots[0] = None;
        session.vitals.cooldowns.start(&bundle, 20);
        assert!(!lan.sample_use(&session, &world, &input, true).bundle);
        session.inventory.swap_offhand(0);
        assert!(!lan.sample_use(&session, &world, &input, true).bundle);
    }

    #[test]
    fn statue_prediction_matches_block_use_priority() {
        use voxelcraft::{
            entity::PlayerId,
            inventory::Stack,
            item::Item,
            player::EYE_HEIGHT,
            session::PlayerSession,
            world::{copper::Stage, copper_golem_statue as statue},
        };
        let p = IVec3::new(10, 140, 10);
        let mut world = World::new_remote(Arc::new(Generator::new(263)), 2);
        world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        world.set_block(p, statue::item_block(Stage::Unaffected, false));
        let eye = DVec3::new(10.5, 141., 13.);
        let direction = (p.as_dvec3() + DVec3::splat(0.5) - eye).normalize();
        let mut session = PlayerSession::new(PlayerId::HOST, eye - DVec3::Y * EYE_HEIGHT);
        session.player.yaw = direction.z.atan2(direction.x) as f32;
        session.player.pitch = direction.y.asin() as f32;
        session.vitals.hunger.food = 8.;
        let input = Input { buttons: 16, yaw: session.player.yaw, pitch: session.player.pitch, ..Input::default() };
        for item in [Item::APPLE, Item::HONEY_BOTTLE] {
            let mut lan = Lan::default();
            session.player.yaw = input.yaw;
            session.player.pitch = input.pitch;
            session.inventory.slots[0] = Some(Stack::new(item, 2));
            assert!(
                !lan.sample_use(&session, &world, &input, true).eating,
                "statue use must not predict eating slowdown"
            );
            assert!(lan.sample_use(&session, &world, &Input { buttons: 18, ..input }, true).eating);
            session.player.vehicle = Some(1);
            assert!(!lan.sample_use(&session, &world, &input, true).eating, "riders also use the statue");
            session.player.vehicle = None;
            world.set_block(p, Block::AIR);
            assert!(lan.sample_use(&session, &world, &input, true).eating);
            world.set_block(p, statue::item_block(Stage::Unaffected, false));
            assert!(lan.sample_use(&session, &world, &input, false).eating, "an existing bite continues");
            lan.predictions.push_back((input, LanUse { eating: true, ..LanUse::default() }));
            lan.predictions.clear();
            assert!(lan.sample_use(&session, &world, &input, false).eating, "acknowledging inputs preserves a bite");
            assert!(!lan.sample_use(&session, &world, &Input { buttons: 0, ..input }, false).eating);
            assert!(!lan.sample_use(&session, &world, &input, true).eating, "a new press uses the statue");
            lan.predicted_eating = Some((0, Hand::Main));
            assert!(lan.sample_use(&session, &world, &input, false).eating);
            assert!(
                !lan.sample_use(&session, &world, &input, true).eating,
                "a release/repress between ticks starts anew"
            );
            lan.predicted_eating = Some((0, Hand::Main));
            session.inventory.slots[1] = Some(Stack::new(item, 2));
            assert!(!lan.sample_use(&session, &world, &Input { selected: 1, ..input }, false).eating);
            lan.predicted_eating = None;
            assert!(
                !lan.sample_use(&session, &world, &input, false).eating,
                "host completion ends the bite at a statue"
            );
            let away = Input { yaw: 0., pitch: 0., ..input };
            session.player.yaw = away.yaw;
            session.player.pitch = away.pitch;
            assert!(lan.sample_use(&session, &world, &away, false).eating, "a newer look-away input can begin eating");
        }
        let mut agent = Agent::new(eye);
        agent.session.inventory.slots[0] = Some(Stack::new(Item::APPLE, 1));
        agent.session.vitals.hunger.food = 8.;
        agent.session.tick_consumption(0, true, &mut crate::entity::Entities::new(263)).unwrap();
        assert_eq!(state(&agent, "test")["consuming"], true);
        agent.session.cancel_consumption();
        assert_eq!(state(&agent, "test")["consuming"], false);
    }

    /// A respawned peer faces the respawn angle while its client's queued
    /// inputs still carry the pre-death look, then follows the client again
    /// once its input reports the angle (or the hold times out).
    #[test]
    fn a_respawn_angle_holds_against_stale_peer_look_until_the_client_adopts_it() {
        let stale = Input { yaw: 3.0, pitch: 1.2, ..Default::default() };
        let mut held = Some((std::f32::consts::FRAC_PI_2, 0.0, Instant::now()));
        assert_eq!(peer_look(&mut held, &stale), (std::f32::consts::FRAC_PI_2, 0.0));
        assert!(held.is_some());
        let adopted = Input { yaw: std::f32::consts::FRAC_PI_2 + std::f32::consts::TAU, pitch: 0.0, ..stale };
        assert_eq!(peer_look(&mut held, &adopted).1, 0.0);
        assert!(held.is_none(), "the client reported the angle");
        let turned = Input { yaw: 1.0, pitch: 0.3, ..stale };
        assert_eq!(peer_look(&mut held, &turned), (1.0, 0.3), "the client owns its look again");
        let mut expired = Some((0.0, 0.0, Instant::now() - Duration::from_secs(3)));
        assert_eq!(peer_look(&mut expired, &stale), (3.0, 1.2));
        assert!(expired.is_none());
    }
    #[test]
    fn a_crowded_frame_loses_the_farthest_displays_before_the_scoreboard_or_end_state() {
        let rows = json!(["near", "middle", "\\\"".repeat(500)]);
        for keep in [2, 1, 0] {
            let mut wanted = json!({
                "self":{"health":20}, "padding":"", "kept":["chest"], "statistics":"score",
                "scoreboard":{"points":12}, "extras":{"fight":{"ticks":5}, "end_crystals":[[0,64,0]]},
                "mobs":[{"uid":7,"look":{"name":"Alice"}}]
            });
            if keep > 0 {
                wanted["extras"]["displays"] = json!(&rows.as_array().unwrap()[..keep]);
            }
            let room = STATE_BYTES - serde_json::to_vec(&wanted).unwrap().len();
            wanted["padding"] = "p".repeat(room).into();
            let mut full = wanted.clone();
            full["extras"]["displays"] = rows.clone();
            let (fitted, shed_looks) = fit_state(full);
            assert!(!shed_looks);
            let frame = Packet::State(fitted.unwrap()).encode().unwrap();
            let Packet::State(received) = Packet::decode(&frame[4..]).unwrap() else { panic!("wrong packet") };
            assert!(received == wanted, "only the nearest {keep} displays fit");
        }
    }

    #[test]
    fn display_entities_do_not_linger_when_the_host_sheds_extras() {
        use voxelcraft::entity::display::Kind;
        let (dir, mut host, mut guest) = appearance_tests::pair("shed-displays");
        let pos = host.agents.players["Alex"].agent.session.player.pos;
        host.mobs.entities.spawn_display(Kind::Interaction, pos);
        appearance_tests::send(&mut host, &mut guest);
        assert_eq!(guest.mobs.entities.displays.len(), 1);
        guest.receive_lan_state(&json!({"extras": null}));
        assert!(guest.mobs.entities.displays.is_empty());
        appearance_tests::send(&mut host, &mut guest);
        assert_eq!(guest.mobs.entities.displays.len(), 1);
        host.mobs.entities.displays.clear();
        appearance_tests::send(&mut host, &mut guest);
        assert!(guest.mobs.entities.displays.is_empty());
        drop((host, guest));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn oversized_state_sheds_optional_parts_instead_of_disconnecting() {
        let big = "x".repeat(1000);
        let mobs: Vec<_> = (0..256).map(|i| json!({"uid": i, "look": {"name": big}})).collect();
        let v = json!({"self": {"health": 20}, "mobs": mobs, "items": big, "extras": {"pad": big}});
        let (fitted, shed) = fit_state(v);
        let fitted = fitted.expect("still sends the player's own state");
        assert!(shed, "looks were dropped");
        assert_eq!(fitted["self"]["health"], 20);
        assert!(fitted["extras"].is_null() && fitted["items"].is_null());
        assert!(serde_json::to_vec(&fitted).unwrap().len() < voxelcraft::lan::MAX_FRAME);
        let small = json!({"self": {}, "mobs": [{"uid": 1, "look": {}}]});
        assert_eq!(fit_state(small.clone()), (Some(small), false));
        // v1.2 Track 5: pot sides go (the host resends them, as it only
        // marks what arrived), the lock's overlay message never does.
        let pots = "1,2,3=".to_owned() + &"y".repeat(300_000);
        let v = json!({"self": {}, "pots": pots, "overlay": "Chest is locked!", "items": big});
        let fitted = fit_state(v).0.unwrap();
        assert!(fitted["pots"].is_null());
        assert_eq!(fitted["overlay"], "Chest is locked!");
        // v1.3 Track 3: pot_wobbles is shed under size pressure too.
        let wobbles: Vec<_> = (0..25_000).map(|i| json!([i, 64, 0, 1, 7])).collect();
        let v = json!({"self": {}, "pot_wobbles": wobbles, "overlay": "keep"});
        let fitted = fit_state(v).0.unwrap();
        assert!(fitted["pot_wobbles"].is_null());
        assert_eq!(fitted["overlay"], "keep");
        // v1.5: an empty boss bar list (which clears the guest's bars)
        // survives shedding; a full one goes.
        let v = json!({"self": {}, "boss_bars": [], "items": "z".repeat(300_000)});
        assert_eq!(fit_state(v).0.unwrap()["boss_bars"], json!([]));
        let bars: Vec<_> = (0..20_000).map(|i| json!({"id": i, "name": "bar"})).collect();
        let v = json!({"self": {}, "boss_bars": bars, "overlay": "keep"});
        assert!(fit_state(v).0.unwrap()["boss_bars"].is_null());
    }

    /// v1.3 Track 3 (UX-03c & UX-02): `state_lite` carries off-hand swing and
    /// aim, and `parse_illusion` decodes an invisible illusioner's four images.
    #[test]
    fn lan_player_offhand_and_illusioner_images_round_trip() {
        let a = Agent::new(DVec3::new(1.0, 64.0, 2.0));
        let using = Using { animation: UseAnimation::Bow, off: true, ticks: 12, duration: 72_000 };
        let v = state_lite(&a, "Guest", Some(0.1), Some(0.2), Some(using));
        assert_eq!(v["swing"], json!(0.1));
        assert_eq!(v["off_swing"], json!(0.2));
        let mut copy = Agent::new(DVec3::ZERO);
        apply(&mut copy, &v);
        assert_eq!(copy.session.using(copy.selected), Some(using));
        apply(&mut copy, &state_lite(&a, "Guest", None, None, None));
        assert_eq!(copy.session.using(copy.selected), None, "let go");
        let il = parse_illusion(&json!([
            2,
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [-1.0, 0.0, 0.0]],
            [[2.0, 0.0, 0.0], [0.0, 2.0, 0.0], [0.0, 0.0, 2.0], [-2.0, 0.0, 0.0]]
        ]))
        .expect("valid illusion");
        assert_eq!(il.ticks, 2);
        assert_eq!(il.offsets[0][0], DVec3::new(1.0, 0.0, 0.0));
        assert_eq!(il.offsets[1][3], DVec3::new(-2.0, 0.0, 0.0));
        assert!(parse_illusion(&json!([0, [], []])).is_none());
    }
    #[test]
    fn an_open_ender_chest_still_sends_the_guest_snapshot() {
        use crate::item::Item;

        let snapshot = json!({"sequence":21,"self":{"health":20},"container":{"kind":"ender_chest","pos":[0,64,0]}});
        let book = Stack::new(Item::WRITABLE_BOOK, 1).with_payload(Payload::WritableBook(vec!["x".repeat(1024); 100]));
        let mut chest = Chest::default();
        chest.slots[1] = Some(Stack::new(Item::DIAMOND, 3));
        chest.slots[2] = Some(book);
        let ordinary = fit_chests(snapshot.clone(), &[("state", &chest)]).0.unwrap();
        assert_eq!(ordinary["container"]["state"], chest.serialize());

        let box_item = Stack::new(voxelcraft::content::shulker_box::item(None), 1);
        let filled = box_item.with_payload(Payload::Container(vec![Some(book); 2]));
        chest.slots[0] = Some(filled);
        let fitted = fit_chests(snapshot, &[("state", &chest)]).0.unwrap();
        let frame = Packet::State(fitted).encode().unwrap();
        let Packet::State(received) = Packet::decode(&frame[4..]).unwrap() else { panic!("wrong packet") };
        assert_eq!(received["sequence"], 21);
        assert_eq!(received["container"]["pos"], json!([0, 64, 0]));
        let view = Chest::deserialize(received["container"]["state"].as_str().unwrap()).unwrap();
        assert_eq!(view.slots[0], Some(box_item));
        assert_eq!(view.slots[1..], chest.slots[1..]);
        assert!(chest.slots[0] == Some(filled));
    }

    #[test]
    fn state_acknowledges_input_while_a_guest_carries_large_books() {
        use crate::inventory::Inventory;
        use crate::item::Item;
        for (page, count) in [("x".repeat(1024), 2), ("書".repeat(1024), 1)] {
            let mut original = Agent::new(DVec3::ZERO);
            let book = Stack::new(Item::WRITABLE_BOOK, 1).with_payload(Payload::WritableBook(vec![page; 100]));
            original.inventory.slots[..count].fill(Some(book));
            let mut old_snapshot = json!({"sequence": 1, "self": state(&original, "Guest")});
            old_snapshot["self"]["inventory"] = json!(original.inventory.serialize());
            assert!(fit_state(old_snapshot).0.is_none(), "inline inventory used to drop the snapshot");
            let mut sender = inventory::Sender::default();
            let mut receiver = inventory::Receiver::default();
            let mut grid = Grid::new(2);
            let mut sequence = 0;
            while let Some(part) = sender.next(&original.inventory, grid) {
                let frame = part.encode().unwrap();
                let Packet::InventoryPart { last, bytes } = Packet::decode(&frame[4..]).unwrap() else {
                    panic!("wrong packet");
                };
                receiver.push(last, &bytes).unwrap();
                if !last {
                    assert_eq!(receiver.current, Inventory::default(), "the update is atomic");
                }
                sequence += 1;
                let snapshot = json!({
                    "sequence": sequence,
                    "self": state(&original, "Guest"),
                    "players": [state_lite(&original, "Scribe", None, None, None)],
                });
                let (snapshot, _) = fit_state(snapshot);
                let snapshot = snapshot.expect("tick state fits throughout inventory transfer");
                Packet::State(snapshot.clone()).encode().unwrap();
                assert_eq!(snapshot["sequence"], sequence);
                let rendered = snapshot["players"][0]["held"].as_str().and_then(stack_from_str).flatten().unwrap();
                assert_eq!(rendered.item, book.item);
                assert!(rendered.payload.is_none());
            }
            assert!(sequence > 1, "the inventory crossed multiple ticks");
            assert_eq!(receiver.current, original.inventory);
            original.inventory.slots[0] = None;
            original.inventory.cursor = Some(book);
            assert!(!sender.current(&original.inventory));
            let Some(Packet::InventoryPart { last: true, bytes }) = sender.next(&original.inventory, grid) else {
                panic!("moving a known book only needs one part");
            };
            assert!(bytes.len() < 512, "the book pages were not sent again");
            receiver.push(true, &bytes).unwrap();
            assert_eq!(receiver.current, original.inventory);
            assert_eq!(sender.revision, receiver.revision);
            grid.cells[0] = original.inventory.cursor.take();
            let Some(Packet::InventoryPart { last: true, bytes }) = sender.next(&original.inventory, grid) else {
                panic!("moving a known book into the crafting grid only needs one part");
            };
            receiver.push(true, &bytes).unwrap();
            assert_eq!(receiver.grid, Some(grid));
            assert_eq!(receiver.current, original.inventory);
        }
    }
    #[test]
    fn session_rules_are_remembered_for_the_next_time_the_world_opens_to_lan() {
        let mut lan = Lan::default();
        lan.cheats = true;
        let saved = lan.rules_text();
        assert_eq!(saved, "1,0");
        // v1.0 R17d: Command Access starts off each time, as Java's does.
        let mut next = Lan::default();
        next.restore_rules(Some(&saved));
        assert!(!next.cheats && !next.pvp);
        lan.pvp = true;
        let mut again = Lan::default();
        again.restore_rules(Some(&lan.rules_text()));
        assert!(!again.cheats && again.pvp);
        // A world saved before this was remembered, or with damaged text, keeps both off.
        for text in [None, Some(""), Some("x"), Some("0,0")] {
            let mut fresh = Lan::default();
            fresh.restore_rules(text);
            assert!(!fresh.cheats && !fresh.pvp, "{text:?}");
        }
        // Command line flags still switch a rule on.
        let mut flagged = Lan::default();
        flagged.pvp = true;
        flagged.restore_rules(Some("0,0"));
        assert!(flagged.pvp);
    }
    #[test]
    fn button_edges_preserve_taps_and_do_not_reopen_a_closed_container() {
        assert_eq!(button_transitions(0, &[(8, true), (8, false)], 0), vec![(8, true), (8, false)]);
        assert!(button_transitions(16, &[], 16).is_empty());
        assert_eq!(button_transitions(16, &[], 0), vec![(16, false)]);
        assert_eq!(button_transitions(0, &[(16, true)], 16), vec![(16, true)]);
    }
    #[test]
    fn other_players_get_a_lite_state_with_what_is_drawn() {
        let mut p = Agent::new(DVec3::new(1.0, 2.0, 3.0));
        p.selected = 2;
        p.inventory.slots[2] = Some(crate::inventory::Stack::new(crate::item::Item::STICK, 1));
        p.inventory.slots[5] = Some(crate::inventory::Stack::new(crate::item::Item::DIAMOND, 64));
        p.inventory.armor[0] = Some(crate::inventory::Stack::new(crate::item::Item::BONE, 1));
        p.player.sneaking = true;
        let lite = state_lite(&p, "Remote", Some(0.1), None, None);
        assert!(lite.get("inventory").is_none(), "no inventory for others");
        let mut copy = Agent::new(DVec3::ZERO);
        apply(&mut copy, &lite);
        assert_eq!(copy.inventory.get(2).unwrap().item, crate::item::Item::STICK);
        assert!(copy.inventory.get(5).is_none());
        assert_eq!(copy.inventory.armor[0].unwrap().item, crate::item::Item::BONE);
        assert!(copy.player.sneaking);
        assert_eq!(copy.player.pos, p.player.pos);
        assert_eq!(lite["swing"], 0.1);
    }
    /// v1.0 gap track 6d: another player's held stack keeps what its
    /// glint depends on (enchantments, a lodestone), so a LAN player's
    /// enchanted item glints in their hand on every screen.
    #[test]
    fn other_players_held_stacks_keep_their_glint() {
        let mut p = Agent::new(DVec3::ZERO);
        let item = crate::item::Item::from_name("diamond sword").expect("the diamond sword is registered");
        let mut sword = crate::inventory::Stack::new(item, 1);
        sword.enchants.set(crate::enchant::Enchantment::Sharpness, 3);
        assert!(sword.has_foil());
        p.inventory.slots[0] = Some(sword);
        p.inventory.offhand = Some(sword);
        let mut copy = Agent::new(DVec3::ZERO);
        apply(&mut copy, &state_lite(&p, "Remote", None, None, None));
        assert_eq!(copy.inventory.get(0), Some(sword));
        assert!(copy.inventory.get(0).is_some_and(|s| s.has_foil()));
        assert!(copy.inventory.offhand.is_some_and(|s| s.has_foil()));
    }
    #[test]
    fn player_snapshot_preserves_progression_and_movement() {
        let mut original = Agent::new(DVec3::new(12.0, 151.0, -8.0));
        original.id = voxelcraft::entity::PlayerId(7);
        original.set_mode(GameMode::Creative);
        original.player.vel = DVec3::new(1.0, -2.0, 3.0);
        original.player.yaw = 1.25;
        original.player.pitch = -0.4;
        original.vitals.health = 13.0;
        original.vitals.hunger.food = 7.0;
        original.vitals.xp.add_levels(9);
        original.sleeping = Some(0.75);
        original.selected = 3;
        // Java's latched sprint and carried movement state reach the client
        // so its replayed inputs move as the host's did.
        original.player.sprinting = true;
        original.player.restore_carried_motion([6, 3, 1, 1]);
        original.player.restore_carried_stuck(DVec3::new(0.25, 0.05, 0.25));
        let frame = Packet::State(state(&original, "Builder")).encode().unwrap();
        let Packet::State(snapshot) = Packet::decode(&frame[4..]).unwrap() else { panic!("wrong packet") };
        let mut restored = Agent::new(DVec3::ZERO);
        apply(&mut restored, &snapshot);
        assert_eq!(restored.player.pos, original.player.pos);
        assert_eq!(restored.player.vel, original.player.vel);
        assert!(restored.player.sprinting);
        assert_eq!(restored.player.carried_motion(), [6, 3, 1, 1]);
        assert_eq!(restored.player.carried_stuck(), DVec3::new(0.25, 0.05, 0.25));
        assert_eq!(restored.mode, original.mode);
        assert_eq!(restored.selected, 3);
        assert_eq!(restored.vitals.health, 13.0);
        assert_eq!(restored.vitals.hunger.food, 7.0);
        assert_eq!(restored.vitals.xp.level, 9);
        assert_eq!(restored.sleeping, Some(0.75));
    }
    fn sync_inventory(
        sender: &mut inventory::Sender,
        receiver: &mut inventory::Receiver,
        inventory: &crate::inventory::Inventory,
    ) {
        while let Some(Packet::InventoryPart { last, bytes }) = sender.next(inventory, Grid::new(2)) {
            receiver.push(last, &bytes).unwrap();
        }
    }

    /// Inventory updates carry the guest's stack contents. Equipment views
    /// preserve visible components such as armor trim.
    #[test]
    fn snapshots_carry_stack_components() {
        use crate::inventory::{
            Stack,
            components::{self, Payload, Trim, TrimMaterial, TrimPattern, WrittenBook},
        };
        use crate::item::{ArmorMaterial, ArmorPiece, Item};
        let helmet = Stack {
            trim: Some(Trim { pattern: TrimPattern::Eye, material: TrimMaterial::Lapis }),
            ..Stack::new(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Diamond), 1)
        };
        let book = Stack::new(Item::BOOK, 1).with_payload(Payload::WrittenBook(WrittenBook {
            title: "Log".into(),
            author: "Host".into(),
            pages: vec!["day one".into(), "day two".into()],
            resolved: true,
            ..Default::default()
        }));
        let bundle = Stack::new(Item::PAPER, 1).with_payload(Payload::Bundle(vec![helmet, book]));
        let dyed = components::apply_dyes(Stack::new(Item::WOLF_ARMOR, 1), &[crate::color::DyeColor::Pink]).unwrap();
        let mut original = Agent::new(DVec3::new(1.0, 151.0, 1.0));
        original.selected = 1;
        original.inventory.slots[0] = Some(bundle);
        original.inventory.slots[1] = Some(book);
        original.inventory.slots[2] = Some(dyed);
        original.inventory.armor[0] = Some(helmet);
        original.inventory.cursor = Some(bundle);
        let mut receiver = inventory::Receiver::default();
        sync_inventory(&mut inventory::Sender::default(), &mut receiver, &original.inventory);
        assert_eq!(receiver.current, original.inventory);
        assert_eq!(receiver.current.get(0).unwrap().bundle_contents(), [helmet, book]);
        let frame = Packet::State(state_lite(&original, "Scribe", None, None, None)).encode().unwrap();
        let Packet::State(lite) = Packet::decode(&frame[4..]).unwrap() else { panic!("wrong packet") };
        let mut copy = Agent::new(DVec3::ZERO);
        apply(&mut copy, &lite);
        assert_eq!(
            (copy.inventory.get(1), copy.inventory.armor[0]),
            (Some(Stack { payload: None, ..book }), Some(helmet))
        );
    }

    /// v0.18 Track 4: the spawn eggs come after every v0.17 palette entry,
    /// so an older palette code still means the same item; the End crystal,
    /// v0.17's last entry, keeps its code.
    #[test]
    fn legacy_palette_codes_keep_their_items() {
        let crystal = Stack::new(crate::entity::crystal::END_CRYSTAL, 1);
        assert_eq!(encode_slot(SlotRef::Palette(crystal)), Some(LEGACY_END_CRYSTAL_CODE));
        let decoded = decode_slot(LEGACY_END_CRYSTAL_CODE, Container::Inventory, GameMode::Creative, 2);
        assert_eq!(decoded, Some(SlotRef::Palette(crystal)));
        // The eggs (with v1.0 Track 7's Ender Dragon egg), then v1.0 Track
        // 5's trail sherds, v1.4 Track 4's nine, v1.5 Track 4's command
        // block minecart, v1.9 Track 3's ice ball, v1.9 Track 4's
        // frostbite egg and v1.9 Track 6's Flurry disc, all after the End
        // crystal; then v1.9's blocks (`Block::appended_palette`: Track 1's
        // and Track 2's) and Track 3's Freezing potions.
        let palette: Vec<_> = crate::item::Item::creative_palette().collect();
        let crystal_at = palette.iter().position(|&i| i == crate::entity::crystal::END_CRYSTAL).unwrap();
        let eggs = voxelcraft::content::spawn_egg::classic().count();
        let sherds = usize::from(
            voxelcraft::world::archaeology::TRAIL_ITEM_END - voxelcraft::world::archaeology::TRAIL_ITEM_FIRST
                + voxelcraft::world::archaeology::DESERT_ITEM_END
                - voxelcraft::world::archaeology::DESERT_ITEM_FIRST,
        );
        let appended: Vec<_> =
            voxelcraft::world::block::Block::appended_palette().map(crate::item::Item::from_block).collect();
        let v1_9 = 3 + appended.len() + 4;
        let after = &palette[crystal_at + 1..];
        let map_blocks = voxelcraft::world::technical_blocks::PALETTE.map(crate::item::Item::from_block);
        assert_eq!(after.len(), eggs + sherds + 1 + v1_9 + map_blocks.len() + 1);
        assert!(after[..eggs].iter().all(|&i| voxelcraft::content::spawn_egg::is_spawn_egg(i)));
        let late = &after[eggs + sherds..];
        assert_eq!(
            &late[..4],
            &[
                crate::item::Item::COMMAND_BLOCK_MINECART,
                voxelcraft::content::ice_ball::ICE_BALL,
                voxelcraft::content::spawn_egg::FROSTBITE,
                voxelcraft::world::jukebox::FLURRY
            ]
        );
        assert_eq!(&late[4..4 + appended.len()], &appended[..]);
        assert!(appended.iter().any(|i| i.block().is_some_and(|b| voxelcraft::world::ice_blocks::owns(b.0))));
        let (potions, added) = late[4 + appended.len()..].split_at(4);
        let (blocks, stick) = added.split_at(map_blocks.len());
        assert_eq!(blocks, &map_blocks);
        assert_eq!(stick, [crate::item::Item::DEBUG_STICK]);
        assert!(potions.iter().all(|i| i.as_potion().or_else(|| i.as_splash_potion()).is_some()));
    }
    /// 1000 + 1645: the End crystal was the last of v0.17's 1646 palette entries.
    const LEGACY_END_CRYSTAL_CODE: u16 = 2645;

    /// v1.6 Track 6: a guest's creative pick of an Operator Utilities item
    /// (its palette code, as the guest's screen sends it) is taken only
    /// from an operator in Creative; other items from anyone in Creative,
    /// and no palette pick outside Creative.
    #[test]
    fn the_host_checks_creative_picks_of_operator_items() {
        let inventory = Container::Inventory;
        for item in [
            crate::world::command_block::item_state(crate::world::command_block::Kind::Impulse),
            crate::world::command_block::item_state(crate::world::command_block::Kind::Repeating),
        ]
        .map(crate::item::Item::from_block)
        .into_iter()
        .chain([crate::item::Item::COMMAND_BLOCK_MINECART, crate::item::Item::DEBUG_STICK])
        {
            let code = encode_slot(SlotRef::Palette(Stack::new(item, 1))).unwrap();
            let slot = decode_slot(code, inventory, GameMode::Creative, 2).unwrap();
            assert!(!palette_pick_allowed(slot, false), "{item:?} needs an operator");
            assert!(palette_pick_allowed(slot, true), "{item:?} for an operator");
            assert!(decode_slot(code, inventory, GameMode::Survival, 2).is_none(), "{item:?} outside Creative");
        }
        let stone = encode_slot(SlotRef::Palette(Stack::new(crate::item::Item::from_block(Block::STONE), 1))).unwrap();
        let slot = decode_slot(stone, inventory, GameMode::Creative, 2).unwrap();
        assert!(palette_pick_allowed(slot, false));
        assert!(palette_pick_allowed(SlotRef::Inventory(3), false));
    }

    #[test]
    fn slots_are_bounded_and_validated_against_the_authoritative_screen() {
        let inventory = Container::Inventory;
        assert!(decode_slot(35, inventory, GameMode::Survival, 2).is_some());
        assert!(decode_slot(36, inventory, GameMode::Survival, 2).is_none());
        assert!(decode_slot(104, inventory, GameMode::Survival, 2).is_none());
        assert!(decode_slot(104, Container::CraftingTable(None), GameMode::Survival, 3).is_some());
        assert!(decode_slot(200, inventory, GameMode::Survival, 2).is_none());
        assert!(decode_slot(200, Container::Chest(IVec3::ZERO), GameMode::Survival, 2).is_some());
        assert!(decode_slot(300, inventory, GameMode::Survival, 2).is_none());
        assert!(decode_slot(1000, inventory, GameMode::Survival, 2).is_none());
        assert!(decode_slot(u16::MAX, inventory, GameMode::Creative, 2).is_none());
        let item = crate::item::Item::from(Block::DIRT);
        let slot = encode_slot(SlotRef::Palette(Stack::new(item, 1))).unwrap();
        assert!(
            matches!(decode_slot(slot,inventory,GameMode::Creative,2),Some(SlotRef::Palette(decoded)) if decoded==Stack::new(item, 1))
        );
    }
}
