//! Window, input and the per-frame game loop.

mod across_levels;
mod actions;
mod advancements;
mod agent_menu;
mod agents;
mod anvil;
mod banners;
mod beacon;
mod bed;
mod benchmark;
mod bonus_chest;
mod books;
mod boss_bars;
mod bow;
mod bucket;
mod bundles;
mod chat_click;
mod clicks;
mod command_block_edit;
mod command_help;
mod commands;
mod conduit;
mod console;
mod containers;
mod crafter;
mod creative;
mod credits;
mod death;
mod debug;
mod debug_world;
mod dialogs;
mod dimension;
mod distortion;
mod doors;
mod enchanting;
mod fishing_lines;
mod flight;
mod focus_nav;
mod fov;
mod frame_limit;
mod fullscreen;
mod gamepad;
mod guest_travel;
mod gui;
mod hand;
mod hands;
mod hearts;
mod hud;
mod in_bed;
mod item_review;
mod item_scene;
mod items;
mod jigsaw_edit;
mod keys;
mod lan;
mod levels;
// v1.10 Track 2 (UX-03b): the loading overlay and Monochrome Logo.
mod loading;
mod locator;
// Round 2 of the Enhanced effects: each track's inputs.
mod look;
pub(crate) mod mac_quit;
mod menu;
mod mobs;
mod mod_menus;
pub(crate) mod mods;
mod options;
mod pacing;
mod pad_menu;
mod particles;
mod patterns;
mod player_actions;
mod portal_travel;
mod preview;
mod raid;
mod recipe_book;
// v1.6 Track 4 (DEF-05): resource packs.
mod resource_packs;
mod save;
mod saving;
mod scoreboard;
mod screen;
mod screen_effects;
mod screen_keys;
mod screenshots;
pub(crate) mod scripted_keys;
mod search;
pub(crate) mod server;
mod server_admin;
mod server_commands;
// v1.11 Track 1: a dedicated server's `logs/` and `server.properties`.
// v1.11 Track 2: operators, whitelist and bans.
mod server_lists;
mod server_log;
mod server_properties;
mod settings;
mod show;
pub use show::Show;
mod sign_edit;
mod skins;
mod smithing;
mod smooth;
mod sound_instances;
mod spectator;
mod split;
mod startup;
mod statistics;
mod structure_block_edit;
// v1.12 Track 2.
mod suggestions;
mod tab_list;
mod tick;
mod toasts;
mod trading;
mod trial;
mod utilities;
mod workstations;
pub use crate::simulation::survival;
pub(crate) use settings::{RENDER_SCALE, RENDER_SCALE_STEP};
pub use voxelcraft::rules::GameMode;
mod title;
mod tooltips;
mod view;
mod weather;
mod window_focus;
// v1.7 Track 5: the world border's wall and warning.
mod wither;
mod world_border;
mod world_icon;
pub(crate) mod world_options;

use std::sync::Arc;
use std::time::{Duration, Instant};

use glam::{DVec3, IVec3};
use rustc_hash::FxHashSet;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{DeviceEvent, DeviceId, ElementState, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, Icon, Window, WindowId};

use crate::Args;
use crate::entity::model::flying::line::{self, Lens};
use crate::inventory::{Inventory, Stack};
use crate::item::Item;
use crate::player::{MoveInput, Player};
use crate::render::{FrameParams, Renderer};
use crate::simulation::difficulty::Difficulty;
use crate::world::World;
use crate::world::block::Block;
use crate::world::storage::{LevelInfo, SessionLock, Storage};
use crate::world::terrain::{Dimension, Generation, Generator};
use voxelcraft::entity::passing::Passing;
use voxelcraft::entity::targets::Key;
use voxelcraft::rules::GameRules;

use survival::Vitals;

/// Placement/use repeat; mining timing is owned by the shared session.
const ACTION_REPEAT: f64 = 0.22;
const AUTOSAVE_EVERY: Duration = Duration::from_secs(120);
/// Light [`World::update_players`] may resolve per frame (v0.18 Track 10).
const STREAM_LIGHT_BUDGET: Duration = Duration::from_millis(2);
/// How long `--screenshot` waits, once streaming settles, for fluids to
/// come to rest. Placed water settles well inside it; generation 2's
/// springs can pour for minutes and would otherwise hold a capture open.
const SCREENSHOT_FLUID_WAIT: Duration = Duration::from_secs(5);
/// Seconds of holding right-click to eat (Minecraft's 32 ticks).
const EAT_TIME: f64 = 1.6;
const MOUSE_SENSITIVITY: f32 = 0.0022;
/// Horizon colour at noon (also the fog colour).
const SKY: [f32; 3] = [0.42, 0.62, 0.98];
const ZENITH: [f32; 3] = [0.10, 0.27, 0.80];
const NIGHT_SKY: [f32; 3] = [0.008, 0.012, 0.035];
const NIGHT_ZENITH: [f32; 3] = [0.002, 0.003, 0.012];
const SUNSET: [f32; 3] = [0.95, 0.42, 0.18];

fn window_icon() -> Icon {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!("../../packaging/icons/VoxelCraft.png")));
    let mut reader = decoder.read_info().expect("embedded icon header");
    let mut rgba = vec![0; reader.output_buffer_size().expect("embedded icon size")];
    let frame = reader.next_frame(&mut rgba).expect("embedded icon pixels");
    rgba.truncate(frame.buffer_size());
    Icon::from_rgba(rgba, frame.width, frame.height).expect("embedded RGBA icon")
}

/// Creative mode's starting hotbar.
const CREATIVE_HOTBAR: [Item; 9] = [
    Item::from_block(Block::DIRT),
    Item::from_block(Block::STONE),
    Item::from_block(Block::COBBLESTONE),
    Item::from_block(Block::PLANKS),
    Item::from_block(Block::LOG),
    Item::from_block(Block::BRICKS),
    Item::from_block(Block::GLASS),
    Item::from_block(Block::GLOWSTONE),
    Item::from_block(Block::WATER),
];

/// What the inventory screen is open on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Container {
    /// The player's own inventory (2x2 crafting in survival).
    Inventory,
    /// The authority knows the table's location. A LAN client only
    /// receives the screen kind.
    CraftingTable(Option<IVec3>),
    Furnace(IVec3),
    Chest(IVec3),
    /// The player's own ender inventory, opened at the ender chest in this
    /// cell (controller screens; the keyboard player's is lent to `Chest`).
    EnderChest(IVec3),
    Minecart(u32),
    Brewing(IVec3),
    Enchanting(IVec3),
    Anvil(IVec3),
    Grindstone(IVec3),
    Trading(u64),
    Smithing(IVec3),
    /// v0.15 Track B workstations.
    Stonecutter(IVec3),
    Loom(IVec3),
    Cartography(IVec3),
    /// v0.16 Track C: a beacon's power screen.
    Beacon(IVec3),
    /// v1.13 Track 4: a mod's menu ([`mod_menus`]), which has no block.
    Mod(u32),
}

struct Game {
    /// v1.10 Track 2 (UX-03b): the loading overlay while it shows.
    loading: Option<loading::Overlay>,
    /// v1.13 Track 0: the mods running in this world.
    mods: mods::WorldMods,
    session: voxelcraft::session::PlayerSession,
    /// Exclusive claim on the open save (`session.lock`), released when the game closes.
    session_lock: Option<SessionLock>,
    agents: agents::Agents,
    lan: lan::Lan,
    split: split::Split,
    pads: gamepad::Pads,
    /// `--pad-player` screen, seated once the world loads.
    virtual_pad: Option<String>,
    console: console::Console,
    search: search::Search,
    renderer: Gpu,
    world: World,
    camera: voxelcraft::camera::CameraMode,
    scripted_ride: Option<String>,
    storage: Storage,
    /// Keys and mouse buttons held down during play (the binding table
    /// looks actions up in it).
    keys: FxHashSet<keys::Input>,
    /// Sneak and Sprint while their Controls option is Toggle.
    sneak_toggled: bool,
    sprint_toggled: bool,
    /// An immediate respawn waits for the step that killed the player
    /// (a blast, a save's settling) to finish; the next frame runs it, as
    /// Java's client sends its respawn request after the death.
    respawn_due: bool,
    /// Java's `ScrollWheelHandler`: wheel movement short of a whole notch.
    scroll: f64,
    /// v1.0 gap track 6: the hovered bundle's selected stack, and the
    /// bundle wheel's own part-notches (`BundleMouseActions`).
    bundle_selection: Option<(hud::SlotRef, usize)>,
    bundle_scroll: f64,
    /// v1.0 final track F1: the mouse's drag, double-click and last
    /// shift-click on container screens (`AbstractContainerScreen`).
    screen_mouse: clicks::ScreenMouse,
    frame_limit: frame_limit::FrameLimit,
    /// The open menu drew something that moves on its own ([`pacing`]).
    menu_moves: bool,
    /// v1.14 Track 7: what the host's view keeps between ticks, the nausea
    /// and portal warp (Distortion Effects) and the messages among it.
    view: view::View,
    /// v1.0 R15b: the lightmap's block-light flicker and a Wither boss
    /// bar's world darkening.
    lightmap_clock: voxelcraft::atmosphere::LightmapClock,
    /// The current level's End sky flashes and their delayed sound.
    end_flash: split::LevelFlash,
    /// Shift / Ctrl state (shift-click, Ctrl+Q, sneak-placing).
    modifiers: winit::keyboard::ModifiersState,
    mouse_grabbed: bool,
    /// Preserve taps that begin and end between fixed game ticks.
    jump_pressed: bool,
    /// Shared world difficulty (old saves default to Normal).
    difficulty: Difficulty,
    /// World-wide one-life flag; locks difficulty to Hard.
    hardcore: bool,
    /// v1.0 R2: the host's health hearts (`Hud`'s blink and tick count).
    hearts: hearts::Hearts,
    /// v1.0 R2: each agent's hearts, for the split-screen views.
    seat_hearts: std::collections::HashMap<String, hearts::Hearts>,
    /// Java's `DifficultyLocked`: the Options screen's lock was used.
    difficulty_locked: bool,
    /// v1.0 R17d: Java's `allowCommands` (`level.dat`): whether the
    /// world's owner, and guests given command access, may run commands.
    allow_commands: bool,
    /// v1.0 R17d: Java's world `GameType` (`level.dat`), the default game
    /// mode new players start in, apart from the host's own.
    default_mode: GameMode,
    gamerules: GameRules,
    inventory_open: bool,
    /// Crafting grid of the open screen: 2x2 in the inventory, 3x3 at a
    /// crafting table. Emptied back into the inventory when it closes.
    craft: crate::crafting::Grid,
    /// v0.18 Track 5: the recipe book's view (tab, page, search, ghost).
    recipe_book: recipe_book::View,
    /// v1.4 Track 3: Java's toasts (advancements, recipes).
    toasts: toasts::Toasts,
    /// v0.18 Track 4: the creative screen's tab, scroll and scrollbar drag.
    creative: creative::State,
    /// v0.18 Track 4: saved hotbars (`HotbarManager`), per install.
    hotbars: voxelcraft::creative::Hotbars,
    /// `saves/hotbars.txt`; `None` in scripted runs, which save nothing.
    hotbars_path: Option<std::path::PathBuf>,
    /// Rows scrolled in the stonecutter's recipe list or the loom's
    /// pattern list (v0.15 Track B), or the merchant's offers (`scrollOff`,
    /// v1.0 R17c).
    work_scroll: usize,
    /// v1.0 R17c: the merchant screen's scroller is held (`isDragging`).
    trade_drag: bool,
    /// R16c: the merchant and payment slots last seen, so a change sounds
    /// `notifyTradeUpdated` whichever input made it.
    trade_seen: Option<(u64, [Option<crate::inventory::Stack>; 2])>,
    /// R16c: the mount and its saddle and body slots last seen on its
    /// screen, so gear put on there sounds as `onEquipItem` plays it.
    mount_seen: Option<(u32, [Option<crate::item::Item>; 2])>,
    /// R16c: `Hud.lastBubblePopSoundPlayed`, the air bubble whose pop last
    /// sounded (0 out of water).
    bubble_popped: i32,
    /// Mouse position in physical pixels (for the inventory screen).
    cursor_px: (f32, f32),
    /// The host player's hands and open screen.
    body: gamepad::Body,
    show_hud: bool,
    /// v0.18 Track 9: this frame's captions (Closed Captions).
    captions: Vec<crate::audio::subtitles::Shown>,
    hand: hand::HandAnim,
    last_frame: Instant,
    clock: crate::simulation::FixedClock,
    previous_eye: DVec3,
    rendered_eye: DVec3,
    /// Each split-screen view's atmosphere state (v0.18 Track 8): the
    /// biome blend Java's fog reads, its rain fog and water vision.
    atmosphere_views: std::cell::RefCell<Vec<split::ViewAtmosphere>>,
    /// Fraction of the day: 0 sunrise, 0.25 noon, 0.5 sunset, 0.75 midnight.
    day_time: f64,
    /// Completed daylight cycles for `/time query day`.
    day_count: i64,
    /// R15c (ENV-05): Java 26.3's `WorldClocks.THE_END` total ticks: its own
    /// clock, ticked with the Overworld's (`ServerClockManager.tick`) and
    /// set by `/time` in the End; the End's flashes read it.
    end_clock: i64,
    /// v1.14 Track 0: the world's bonus chest: whether one is still to be
    /// placed, or was. Track 16 places it.
    bonus_chest: crate::world::world_type::BonusChest,
    /// Whether this player has already seen the end credits.
    credits_seen: bool,
    /// Seconds into the credits while they play.
    credits: Option<f32>,
    /// v1.0 gap Track 8f: ender pearls kept with their owners while the
    /// owner or the pearl is out of this level, saved with each owner's
    /// player data.
    owned_pearls: voxelcraft::entity::saved_projectiles::OwnedPearls,
    /// v1.0 second gap round R8b: ticks into the elder guardian's curse
    /// before the host's eyes (`ElderGuardianParticle`), while it shows.
    elder_curse: Option<u32>,
    /// Shared spawn changed by `/setworldspawn`. A missing level falls back
    /// to the Overworld without overwriting the saved pack key.
    world_spawn: glam::IVec3,
    world_spawn_dimension: Dimension,
    missing_world_spawn_dimension: Option<Box<str>>,
    world_spawn_angle: [f32; 2],
    weather: weather::Weather,
    /// Surface Detail's wet ground and settled snow, eased toward the weather.
    weathering: crate::render::look::Weathering,
    weather_verts: Vec<crate::render::weather::WeatherVertex>,
    started: Instant,
    /// `--animation-time`: the animation clock stays here instead of running.
    animation_time: Option<f32>,
    /// Compass and clock needles wobbling outside the Overworld.
    dial_wobble: std::cell::Cell<(crate::item::Wobbler, crate::item::Wobbler)>,
    /// Round 2's sky (T4): how wet the air is after rain, and the cold share
    /// of the land round the eye (`look::sky`).
    sky_memory: std::cell::Cell<look::SkyMemory>,
    last_save: Instant,
    // HUD/F3 stats, refreshed twice a second using presented frames.
    stats_since: Instant,
    frames: u32,
    frame_time_sum: f64,
    fps: f64,
    cpu_ms: f64,
    show_debug: bool,
    /// v1.14 Track 9: the debug keys, the debug text's entries and the
    /// screenshots on their way to disk.
    debug: debug::Debug,
    shots: screenshots::Shots,
    smooth: smooth::SmoothCamera,
    /// v1.14 Track 9: the keyboard player's spectator menu and view.
    spectator: spectator::Spectator,
    /// Why the last save failed, until it succeeds again.
    save_error: Option<String>,
    screenshot: Option<String>,
    /// v0.18 Track 7: the world icon's capture (`None` for LAN clients and
    /// scripted runs without `--world-icon`).
    world_icon: Option<world_icon::WorldIcon>,
    /// v0.18 Track 7: `--panorama DIR` and the face being rendered.
    panorama_out: Option<std::path::PathBuf>,
    /// v1.0 gap track 6: `--item-review`'s contact sheets in progress.
    item_review: Option<item_review::ItemReview>,
    panorama_face: Option<usize>,
    screenshot_state: u32,
    /// When `--screenshot` first found streaming settled (see [`SCREENSHOT_FLUID_WAIT`]).
    screenshot_settled: Option<Instant>,
    open_trading: bool,
    /// v1.0 R17c: `--open-book`, done once the world is loaded.
    open_book: bool,
    place: Vec<(glam::IVec3, Block)>,
    /// `--command` lines, run after the placements.
    scripted_commands: Vec<String>,
    /// v1.14 Track 9: `--press`, pressed once the scene has settled.
    scripted_keys: Vec<scripted_keys::Chord>,
    /// `--sign` front texts, written after `--place`.
    signs: Vec<(glam::IVec3, [String; 4])>,
    /// v1.0 second gap round R5: `--pot` sides (captures).
    pots: Vec<(glam::IVec3, [Option<Item>; 4])>,
    carts: Vec<(crate::entity::minecart::CartKind, glam::IVec3, bool)>,
    /// R18: the sound instances wanted this tick (kept to reuse its room),
    /// and the host's elytra wind instance.
    sound_instances: Vec<crate::audio::instances::Instance>,
    elytra_sound: sound_instances::ElytraSound,
    decor_scene: Vec<(IVec3, IVec3, Item, Option<Item>)>,
    /// `--brush`: strokes on suspicious blocks, after `--place`.
    brush_scene: Vec<(IVec3, IVec3, u8)>,
    /// R8b: `--gateway-age`, applied once the screenshot's world settles.
    gateway_age: Option<u64>,
    /// `--turn`: degrees per second, and the yaw of the captured frame.
    turn: Option<(f32, Option<f32>)>,
    /// v1.0 gap Track 8c: `--projectile` arrows and tridents to stick in blocks.
    projectile_scene: Vec<(bool, IVec3, bool)>,
    /// `--open-block`: a container to open once placements are done.
    open_block: Option<IVec3>,
    /// `--drop`: thrown once the world has loaded.
    drop: Vec<(Item, u8)>,
    /// `--orbs` awards, spawned with the `--drop` items.
    orbs: Vec<u32>,
    placed: bool,
    /// `--bench-render`: per-frame wall times (CPU + GPU, serialised).
    bench_render: Option<Vec<f64>>,
    benchmark: Option<benchmark::Run>,
    frame_started: Option<Instant>,
    audio: crate::audio::Audio,
    mobs: mobs::Mobs,
    particles: crate::particles::System,
    /// Open menu screens (the game is paused while one is up).
    menu: gui::Stack<Game>,
    /// What a controller asked the menus for during the frame, for the app.
    menu_action: Option<menu::MenuAction>,
    /// v0.18 Track 2: the death screen and its quit confirmation, apart
    /// from `menu` because they don't pause the game.
    death: gui::Stack<Game>,
    /// v1.0 R17: game ticks this client has run (Java's client ticks),
    /// which the death screens' 20-tick delays count.
    client_ticks: u64,
    /// v0.18 Track 2: the anvil screen's name box.
    anvil_name: anvil::NameBox,
    /// v1.9 Track 8: the keyboard focus of the open gameplay screen.
    screen_focus: screen_keys::ScreenFocus,
    /// v1.7 Track 4 (DEF-05): files dropped on the window this frame.
    dropped: Vec<std::path::PathBuf>,
    /// v1.7 Track 4 (DEF-05): jukeboxes whose record a resource pack plays
    /// (the game's tune stays silent there).
    pack_records: Vec<(Dimension, glam::IVec3)>,
    /// v1.8 Track 4 (DEF-05): Java's `SystemToast` over the game (a pack
    /// copy failure from the pause menu's Resource Packs screen).
    system_toast: Option<gui::SystemToast>,
    /// The window has had keyboard focus at some point (losing focus only
    /// pauses after that, not when the game starts in the background).
    had_focus: bool,
    /// Another window has the keyboard, so the mouse is its own too.
    away: bool,
    settings: settings::Settings,
    /// v1.5 Track 6 (DEF-04): the players' skins.
    skins: skins::Skins,
    /// Where options are saved; `None` for scripted runs (screenshots,
    /// benchmarks), which neither read nor write them.
    settings_path: Option<std::path::PathBuf>,
    session_options: settings::SessionOptions,
    /// Carried through a world for the title screen.
    updates: crate::update::Updater,
    /// v1.6 Track 4 (DEF-05): carried through a world for the title screen.
    packs: resource_packs::Packs,
    /// Name shown in the world list (the save folder's name may differ).
    world_name: String,
    /// Terrain generator the world was made with: 1 before v0.6's
    /// 1.18-style Overworld, 2 since. Kept so old worlds stay marked.
    terrain_version: u8,
    dimension: Dimension,
    /// The overworld's furnaces, chests and items while the player is in
    /// the Nether (saved in the root level file).
    overworld_props: std::collections::BTreeMap<String, String>,
    /// Read once along with saved tickets. A loaded level's live border
    /// always takes precedence, even during a background tick.
    unopened_nether_border: crate::world::border::WorldBorder,
    /// Travelling: where the player goes once the ground there has loaded.
    arrival: Option<dimension::Arrival>,
    /// v1.0 gap Track 8b: the server's Nether portal countdown (Java's
    /// `PortalProcessor`), which carries on across a trip as Java's does.
    portal: crate::world::portal::PortalProcessor,
    /// v1.0 gap Track 8b: the client's own `insidePortalThisTick`, set as the
    /// player moves through a Nether portal and used up by the portal look
    /// (`LocalPlayer.handlePortalTransitionEffect`) the same tick.
    portal_seen: bool,
    /// A trip refused because the save failed: stepping out rearms it.
    portal_locked: bool,
    /// Java's `portalCooldown` after a portal or gateway trip, in seconds
    /// (`Player.getDimensionChangingDelay`, 10 ticks); touching a portal or
    /// gateway meanwhile restarts it rather than using it.
    portal_cooldown: f64,
    /// v1.0 gap Track 8c: Nether portals owed by trips the
    /// `allow_entering_nether_using_portals` rule refused (Java's
    /// `getPortalDestination` builds the exit portal before
    /// `teleportToPortalDestination` refuses the trip), built when the
    /// Nether next loads ([`dimension::OwedPortal`]). Saved in the root
    /// level file.
    owed_portals: Vec<dimension::OwedPortal>,
    /// v1.0 final Track F2: entities that went through portals to other
    /// dimensions, waiting for them to load ([`portal_travel::PortalArrival`]).
    /// Saved in the root level file.
    portal_arrivals: Vec<portal_travel::PortalArrival>,
    /// v1.0 final Track F2: the vehicle the host rides through a portal to
    /// another dimension, out of the level until the host arrives.
    carried_vehicle: Option<voxelcraft::entity::portal_travel::Departure>,
    /// v1.5 Track 5: other players a command sent to the dimension the host
    /// is travelling to, and where each arrives ([`Game::command_travel`]).
    command_arrivals: Vec<(voxelcraft::entity::PlayerId, DVec3)>,
    /// v1.0 final F11: the other dimensions that have been loaded, run in
    /// the background as Java runs them ([`levels`]).
    levels: Vec<levels::Level>,
    /// v1.4 Track 5: what commands still have to show or do outside the
    /// world ([`Game::apply_command_outputs`]).
    command_outputs: Vec<voxelcraft::commands::Output>,
    /// The state of selectors' random choices.
    command_seed: u64,
    /// v1.7 Track 5 (DEF-03): `/tick`'s rate, freeze, steps and sprint
    /// (`ServerTickRateManager`; not saved, as in Java).
    tick_rate: voxelcraft::simulation::tick_rate::TickRate,
    /// `/title`'s texts on this screen.
    titles: voxelcraft::commands::display::Titles,
    /// v1.5 Track 2: the world's objectives, scores and teams (a LAN
    /// guest's copy of the host's displays).
    scoreboard: voxelcraft::scoreboard::Scoreboard,
    /// v1.5 Track 3: `/data … storage`'s compounds, saved with the world.
    command_storage: voxelcraft::commands::data::CommandStorage,
    /// v1.7 Track 6: `/stopwatch`'s stopwatches, saved with the world.
    stopwatches: voxelcraft::commands::stopwatch::Stopwatches,
    /// v1.6 Track 2: the functions the world's data packs give and
    /// `/schedule`'s events, saved with the world.
    functions: voxelcraft::commands::function::Functions,
    /// v1.6 Track 3: the data packs' predicates, item modifiers, loot tables
    /// and slot sources, rebuilt with the functions on every reload.
    loot_registries: Arc<voxelcraft::loot_data::Registries>,
    /// v1.5 Track 3: `/bossbar`'s bars, saved with the world (the host's;
    /// a LAN guest draws the ones in its snapshots).
    boss_bars: voxelcraft::bossbar::BossBars,
    /// v1.13 Track 4: every mod's menus, and those waiting for the levels
    /// to be back in place before they show.
    mod_menus: voxelcraft::session::menus::ModMenus,
    waiting_menus: Vec<(crate::entity::PlayerId, u32)>,
    /// v1.6 Track 1: the world's data packs (the built-in data alone for a
    /// LAN guest, which uses the host's).
    data_packs: voxelcraft::datapack::PackManager,
    /// The custom bars' eased fills on this screen.
    boss_bar_lerp: std::cell::RefCell<voxelcraft::bossbar::Lerping>,
    /// v1.0 final F11: the current level's chunk tickets and empty time
    /// (a background level carries its own).
    tickets: voxelcraft::world::tickets::Tickets,
    empty_time: voxelcraft::world::tickets::EmptyTime,
    /// v1.0 final F11: a background level is swapped in and ticking: the
    /// host and the players in the host's level aren't in it.
    unattended: bool,
    /// v1.10 Track 1: the host's level while another is swapped in
    /// ([`Game::with_level`]).
    host_dimension: Option<Dimension>,
    /// v1.10 Track 1: LAN guests between levels ([`guest_travel`]).
    player_trips: Vec<guest_travel::PlayerTrip>,
    /// v1.10 Track 1: guests' pearls that landed in another level than
    /// theirs: the owner, the level and where.
    guest_pearls: Vec<(voxelcraft::entity::PlayerId, Dimension, DVec3)>,
    /// v1.10 Track 1: command trips of the host's party asked for while
    /// another level was swapped in, made once the host's is back.
    deferred_travels: Vec<(voxelcraft::entity::PlayerId, Dimension, DVec3)>,
    /// v1.12 Track 1: every level's players as one server's
    /// ([`across_levels`]).
    across: across_levels::Across,
    /// Each dimension's sleepers (`ServerLevel.sleepStatus`).
    sleepers: std::collections::HashMap<Dimension, voxelcraft::simulation::sleep::SleepStatus>,
    /// v1.14 Track 7: "Saving world" while the world saves.
    saving: saving::Indicator,
    /// `--show`'s list, and the frames it has run for.
    shows: (Vec<Show>, u32),
    /// v1.0 final F11: the host's pearl landed in another level (its
    /// dimension and where): the host goes there after the levels tick.
    pearl_trip: Option<(Dimension, DVec3)>,
    /// v1.8 Track 7 (DEF-03): the locator bar's waypoints ([`locator`]).
    locator: locator::Locator,
    /// v1.8 Track 7: the dialog registry, rebuilt with the data packs (a
    /// LAN guest's copy of its host's), and a dialog on its way.
    dialogs: dialogs::Dialogs,
    /// v1.11 Track 0: a dedicated server's own state; `None` in the desktop
    /// game. With it the game has no host ([`Game::has_host`]).
    server: Option<server::Server>,
    /// v1.11 Track 2: `/save-off` (`MinecraftServer.setAutoSave(false)`):
    /// a dedicated server's autosave is skipped until `/save-on`.
    /// `/save-all` and stopping still save.
    server_saving_off: bool,
}

pub struct App {
    args: Args,
    pub(crate) graphics_error: Option<String>,
    saves_dir: std::path::PathBuf,
    save_on_exit: bool,
    game: Option<Game>,
    /// The title screen, while no world is loaded.
    title: Option<title::Title>,
    pacing: pacing::Pacing,
}

/// Run tests which replace the process-wide pack registries in a fresh
/// process, without racing ordinary tests that assume vanilla data.
#[cfg(test)]
pub(crate) fn isolated_pack_test() -> bool {
    const CHILD: &str = "VC_TEST_PACK_CHILD";
    let test = std::thread::current();
    let name = test.name().unwrap();
    if std::env::var(CHILD).as_deref() == Ok(name) {
        return true;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env(CHILD, name)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("1 passed"),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    false
}

impl App {
    pub fn new(args: Args, saves_dir: std::path::PathBuf) -> Self {
        let save_on_exit = args.screenshot.is_none() && !args.bench_render && args.benchmark_scene.is_none();
        Self {
            args,
            saves_dir,
            save_on_exit,
            game: None,
            title: None,
            graphics_error: None,
            pacing: Default::default(),
        }
    }

    /// Loads (or creates) a world and leaves the title screen. Debug
    /// options like `--give` only apply to the first world of a session.
    fn play(&mut self, shell: Shell, world_dir: &str, new: Option<title::NewWorld>) {
        self.play_with_packs(shell, world_dir, new, false);
    }

    fn play_with_packs(&mut self, mut shell: Shell, world_dir: &str, new: Option<title::NewWorld>, safe_mode: bool) {
        let scripted = self.args.screenshot.is_some() || self.args.bench_render || self.args.benchmark_scene.is_some();
        let opened = self.prepare_world(world_dir, new.as_ref(), safe_mode, scripted, &shell.mods);
        let (data, lock) = match opened {
            Ok(loaded) => loaded,
            Err(failure) => {
                use startup::OpenFailure;
                let message = failure.message();
                log::error!("cannot open world '{world_dir}': {message}");
                if scripted {
                    eprintln!("cannot open world '{world_dir}': {message}");
                    std::process::exit(1);
                }
                let mut title = title::Title::new(shell, &self.saves_dir);
                match failure {
                    OpenFailure::Level(_) => title.show_recover(world_dir),
                    OpenFailure::Access(e) => {
                        title.show_select();
                        title.world_error("Couldn't open the world", e);
                    }
                    OpenFailure::Packs { error, can_recover } => {
                        title.show_select();
                        if can_recover {
                            title.pack_error(world_dir, error);
                        } else {
                            title.world_error(
                                &voxelcraft::resource_pack::strings::get("dataPack.validation.failed"),
                                error,
                            );
                        }
                    }
                }
                self.title = Some(title);
                return;
            }
        };
        shell.show_mod_assets(!safe_mode);
        let mut game = Game::start(shell, &self.args, &self.saves_dir, world_dir, new, data);
        game.session_lock = lock;
        game.apply_settings();
        game.open_mods();
        self.args.clear_one_shot();
        self.title = None;
        self.game = Some(game);
    }

    fn join_lan(&mut self, connection: voxelcraft::lan::Connection, profile: String) {
        let mut shell = self.title.take().expect("title screen").into_shell();
        shell.show_mod_assets(true);
        self.args.join = Some("connected".into());
        let mut game = Game::start(shell, &self.args, &self.saves_dir, "lan-client", None, startup::WorldData::guest());
        game.lan.client = Some(connection);
        game.lan.profile = profile;
        game.session.profile_uuid = voxelcraft::waypoints::player_uuid(&game.lan.profile);
        game.arrival = None;
        game.placed = true;
        game.world =
            World::new_remote(Arc::new(Generator::new(0)), game.settings.render_distance.clamp(2, lan::LAN_VIEW_MAX));
        game.lan.offline_render_distance = Some(game.settings.render_distance);
        // Start at the distance we will ask the host for; its first state may lower it.
        game.settings.render_distance = game.settings.render_distance.clamp(2, lan::LAN_VIEW_MAX);
        game.apply_settings();
        self.args.clear_one_shot();
        self.game = Some(game);
    }

    /// Saves the world and goes back to the title screen.
    fn quit_to_title(&mut self) {
        let Some(mut game) = self.game.take() else { return };
        game.session.stats.award(voxelcraft::session::stats::Custom::LeaveGame);
        // v1.6 Track 5: the leave scores before the save.
        game.track_scores();
        game.get_everyone_up();
        game.close_mods();
        game.save();
        let options_error = game.save_settings().err();
        game.close_lan("Server closed");
        let save_error = game.save_error.take();
        let shell = game.into_shell();
        let mut title = title::Title::new(shell, &self.saves_dir);
        if let Some(reason) = options_error {
            title.options_error(reason);
        }
        if let Some(e) = save_error {
            title.world_error(
                "Couldn't save the world",
                format!(
                    "Could not save the world: {e}. Recent changes may be lost. Check for free disk space and that \
                     the saves folder can be written, then open the world again."
                ),
            );
        }
        self.title = Some(title);
    }
}

/// Why an existing world can't be opened, if its level file is unreadable
/// or missing. Opening it anyway would start a fresh world over the old one.
/// Why the world in `dir` isn't opened, when one of its save folders is a
/// symbolic link (`storage::linked_folder`): saving would write through it,
/// outside the world. Nothing is changed, the link and its target included.
fn linked_world(dir: &std::path::Path, name: &str) -> Option<String> {
    let link = crate::world::storage::linked_folder(dir)?;
    let folder = link.strip_prefix(dir).unwrap_or(&link).display().to_string();
    Some(format!(
        "\"{name}\" has a \"{folder}\" folder that is a link to somewhere else, so saving would change files outside the world. Nothing was opened or changed. Replace the link with a real folder, then try again."
    ))
}

/// Use the exact level we checked. A second read could fail after the
/// check and turn a damaged save into a new world.
fn read_level(storage: &Storage, replacing: bool) -> Result<Option<LevelInfo>, startup::OpenFailure> {
    use startup::OpenFailure::{Access, Level};
    let stage = storage.dir().join(startup::STAGING);
    if crate::world::storage::is_link(&stage) {
        return Err(Access(format!("The replacement folder {} is a link.", stage.display())));
    }
    if stage.join(crate::world::storage::LEVEL_FILE).try_exists().map_err(|e| Access(e.to_string()))? {
        return Err(Access(format!(
            "A previous replacement stopped before finishing. Back up this folder and recover the files in {} before opening the world.",
            stage.display()
        )));
    }
    if replacing {
        return Ok(None);
    }
    if storage.has_chunks_without_level() {
        return Err(Level("its level file is missing".into()));
    }
    if !storage.exists() {
        return Ok(None);
    }
    storage.load_level().map(Some).map_err(|e| Level(format!("its level file is unreadable ({e})")))
}

/// v1.11 Track 0: the window's renderer, which a dedicated server
/// ([`server`]) doesn't have: it opens no window and draws nothing. It
/// derefs to the renderer on the window's own paths (frames, menus, the HUD,
/// the title screen), which a server never runs, so a use there in a server
/// is a bug and stops it with a message; the few a server's tick reaches ask
/// [`Gpu::get_mut`].
#[derive(Default)]
pub(crate) struct Gpu(Option<Renderer>);

impl Gpu {
    /// A dedicated server's: no renderer.
    fn none() -> Self {
        Self(None)
    }

    fn get(&self) -> Option<&Renderer> {
        self.0.as_ref()
    }

    /// The renderer, if the game has a window.
    fn get_mut(&mut self) -> Option<&mut Renderer> {
        self.0.as_mut()
    }

    /// The window's size; with none, the size Java's opens at, so what is
    /// laid out in it still works.
    fn size(&self) -> (u32, u32) {
        self.0.as_ref().map_or((854, 480), |r| r.size())
    }
}

impl From<Renderer> for Gpu {
    fn from(renderer: Renderer) -> Self {
        Self(Some(renderer))
    }
}

impl std::ops::Deref for Gpu {
    type Target = Renderer;
    fn deref(&self) -> &Renderer {
        self.0.as_ref().expect("a dedicated server has no renderer")
    }
}

impl std::ops::DerefMut for Gpu {
    fn deref_mut(&mut self) -> &mut Renderer {
        self.0.as_mut().expect("a dedicated server has no renderer")
    }
}

/// What outlives a world: the window's renderer, sound and options. A game
/// takes it on start and hands it back to the title screen on quit.
pub(crate) struct Shell {
    renderer: Gpu,
    audio: crate::audio::Audio,
    settings: settings::Settings,
    /// Where options are saved; `None` for scripted runs (screenshots,
    /// benchmarks), which neither read nor write them.
    settings_path: Option<std::path::PathBuf>,
    session_options: settings::SessionOptions,
    /// The in-game updater; its check runs once per launch.
    updates: crate::update::Updater,
    /// v1.6 Track 4 (DEF-05): the resource packs.
    packs: resource_packs::Packs,
    /// Controller input: menu navigation on the title screen, then
    /// split-screen players and menus in a world.
    gilrs: Option<gilrs::Gilrs>,
    /// v1.10 Track 2 (UX-03b): the loading overlay while it shows.
    loading: Option<loading::Overlay>,
    /// v1.13 Track 0: the mods read at launch.
    mods: Arc<voxelcraft::mods::Installed>,
}

impl Shell {
    /// Pushes the options the title screen can change to the renderer and audio.
    fn apply_settings(&mut self) {
        self.session_options.edited(&self.settings);
        let s = self.settings;
        if self.renderer.vsync() != s.vsync {
            self.renderer.set_vsync(s.vsync);
        }
        self.renderer.set_brightness(s.brightness);
        self.renderer.set_mipmap_levels(s.mipmap_levels);
        self.audio.set_volumes(|source| s.sound_volume(source));
        self.audio.set_subtitles(s.show_subtitles);
        self.audio.set_notification_time(s.notification_time);
        self.audio.set_directional(s.directional_audio);
        // v1.0 R17b: the sound Device option.
        self.audio.set_device(s.sound_device.name());
    }
}

impl App {
    /// The window's close request (and macOS Command-Q, `mac_quit`). v1.0
    /// R17: as Quit Game, an `options.txt` that can't be written asks
    /// before the game closes (Quit Anyway or Cancel).
    fn close_requested(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(title) = self.title.as_mut() {
            match title.save_settings() {
                Ok(()) => event_loop.exit(),
                Err(reason) => title.confirm_quit_unsaved(reason),
            }
            return;
        }
        let Some(game) = self.game.as_mut() else { return };
        if game.benchmark.is_none()
            && let Err(reason) = game.save_settings()
        {
            game.confirm_quit_unsaved(reason);
            return;
        }
        self.save_on_exit = game.benchmark.is_none();
        event_loop.exit();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.game.is_some() || self.title.is_some() || self.graphics_error.is_some() {
            return;
        }
        // A named world, a fresh one or a scripted run skips the title screen.
        let to_title = self.args.open_menu.as_deref().is_some_and(|m| title::TITLE_MENUS.contains(&m))
            || self.args.benchmark_scene.as_deref() == Some("title");
        let scripted = self.args.screenshot.is_some() || self.args.bench_render || self.args.benchmark_scene.is_some();
        // v1.13 Track 0: before the renderer and the block tables.
        let root = self.saves_dir.parent().unwrap_or(&self.saves_dir);
        let mods = mods::load(&self.args, (!scripted).then(|| root.join("mods")).as_deref());
        voxelcraft::resource_pack::mods::load_mobs(mods.mods());
        if to_title || (self.args.world.is_none() && !self.args.new_world && !scripted) {
            title::preload_panorama();
        }
        let benchmark = self.args.benchmark_scene.is_some();
        let size = self.args.physical_size.unwrap_or(if benchmark { (1920, 1080) } else { (1600, 900) });
        let attrs = Window::default_attributes()
            .with_title("VoxelCraft")
            .with_window_icon(Some(window_icon()))
            .with_inner_size(PhysicalSize::new(size.0, size.1));
        let window_mode = fullscreen::Mode::from_benchmark(self.args.benchmark_window_mode);
        // A benchmark run is invalid once its window is covered, and one
        // started from a terminal or agent opens behind the active app. A
        // fullscreen run has the screen to itself.
        let attrs = if benchmark && window_mode == fullscreen::Mode::Off {
            attrs.with_window_level(winit::window::WindowLevel::AlwaysOnTop).with_active(true)
        } else {
            attrs
        };
        let window = match event_loop.create_window(attrs) {
            Ok(window) => Arc::new(window),
            Err(e) => {
                self.graphics_error = Some(format!("Cannot create the game window: {e}"));
                event_loop.exit();
                return;
            }
        };
        if self.args.benchmark_scene.is_some() {
            window.focus_window();
        }
        crate::launch::mark("window");

        // Saved options, with command-line overrides for this session.
        let settings_path = (!scripted).then(|| self.saves_dir.join("options.txt"));
        let mut settings = settings_path.as_deref().map(settings::Settings::load).unwrap_or_default();
        let session_options = settings::SessionOptions::apply(&mut settings, &self.args);

        if !scripted {
            settings.fullscreen.apply(&window);
        } else if benchmark {
            // Scripted runs save no options, so this lasts for the run, and
            // menus that reapply the option keep it.
            settings.fullscreen = window_mode;
            window_mode.apply_preferring(&window, Some(size));
        }
        let options = if benchmark {
            crate::render::Options {
                frame_latency: self.args.benchmark_frame_latency,
                gpu_timestamps: self.args.benchmark_gpu_timestamps,
                enhanced: settings.enhanced_graphics,
            }
        } else {
            crate::render::Options { enhanced: settings.enhanced_graphics, ..Default::default() }
        };
        let mut renderer = match pollster::block_on(Renderer::new(window, settings.vsync, options)) {
            Ok(renderer) => renderer,
            Err(e) => {
                self.graphics_error = Some(e);
                event_loop.exit();
                return;
            }
        };
        crate::launch::mark("pipelines");
        renderer.force_offscreen = self.args.benchmark_scene.is_some() && self.args.benchmark_offscreen;
        let mut audio = crate::audio::Audio::new(self.args.mute, settings.volume, settings.sound_device.name());
        audio.set_volumes(|source| settings.sound_volume(source));
        audio.set_subtitles(settings.show_subtitles);
        audio.set_notification_time(settings.notification_time);
        audio.set_directional(settings.directional_audio);
        crate::launch::mark("sound");
        let root = self.saves_dir.parent().unwrap_or(&self.saves_dir);
        let source = match &self.args.update_source {
            Some(dir) => crate::update::Source::Folder(dir.clone()),
            None => crate::update::Source::GitHub,
        };
        // Isolated data folders (screenshots, tests) check only a fixture.
        let check = !scripted
            && !self.args.no_update_check
            && settings.check_updates
            && (self.args.data_dir.is_none() || self.args.update_source.is_some());
        let mut updates = crate::update::Updater::new(root, source, check);
        updates.auto = self.args.update_now;
        // A restart after updating must not replay one-shot options such as
        // `--new`, which would replace a world.
        if self.args.data_dir.is_some() {
            updates.restart_args.extend(["--data-dir".into(), root.as_os_str().to_owned()]);
        }
        if let Some(dir) = &self.args.mods_dir {
            updates.restart_args.extend(["--mods-dir".into(), dir.as_os_str().to_owned()]);
        }
        if self.args.no_mods {
            updates.restart_args.push("--no-mods".into());
        }
        if let Some(dir) = &self.args.update_source {
            updates.restart_args.extend(["--update-source".into(), dir.as_os_str().to_owned()]);
        }
        if !scripted {
            // The window and renderer work: tell a pending update it started.
            updates.after_start();
        }
        let gilrs = if self.args.screenshot.is_none() { gamepad::Pads::open() } else { None };
        crate::launch::mark("controllers");
        // v1.6 Track 4 (DEF-05): the saved resource packs (and
        // `--resource-pack`'s), applied before the first screen.
        // v1.8 Track 4: in the saved language (`--lang`'s for this session).
        voxelcraft::resource_pack::lang::set_selected(self.args.lang.as_deref().unwrap_or(settings.lang.as_str()));
        let session = &self.args.resource_packs;
        let mut packs = resource_packs::Packs::load(settings_path.as_deref(), session, &mut settings, mods.mods());
        // Before any chunk is meshed: no remesh needed.
        packs.apply(&mut renderer, &mut audio);
        crate::launch::mark("resource packs");
        // v1.10 Track 2: the loading overlay fades into the first screen
        // (scripted captures and benchmarks go without it).
        let loading = (!scripted).then(|| loading::Overlay::new(Instant::now()));
        let shell = Shell {
            renderer: Gpu::from(renderer),
            audio,
            settings,
            settings_path,
            session_options,
            updates,
            packs,
            gilrs,
            loading,
            mods,
        };
        if let Some(address) = self.args.join.clone() {
            let mut title = title::Title::new(shell, &self.saves_dir);
            title.connect_address(address, self.args.profile.clone());
            self.title = Some(title);
            return;
        }
        match self.args.world.clone() {
            // A world saved by a newer version, or with mods that aren't
            // there, asks first, as from the list.
            Some(world)
                if !to_title
                    && !scripted
                    && !self.args.new_world
                    && title::asks_first(&self.saves_dir, &world, &shell.mods) =>
            {
                let mut title = title::Title::new(shell, &self.saves_dir);
                match title.confirm_open(&world) {
                    Some(title::Action::Play(dir, new)) => self.play(title.into_shell(), &dir, new),
                    _ => self.title = Some(title),
                }
            }
            Some(world) if !to_title => self.play(shell, &world, None),
            None if !to_title && (self.args.new_world || scripted) => self.play(shell, "world", None),
            _ => {
                let mut title = title::Title::new(shell, &self.saves_dir);
                if let Some(menu) = self.args.open_menu.as_deref() {
                    title.open_menu(menu, self.args.world.as_deref(), self.args.world_type.clone());
                }
                title.screenshot = self.args.screenshot.take();
                title.benchmark = benchmark::TitleRun::from_args(&self.args);
                self.title = Some(title);
            }
        }
    }

    /// Route window events to the active title/game screen and handle exit requests.
    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        if matches!(event, WindowEvent::CloseRequested) {
            self.close_requested(event_loop);
            return;
        }
        match &event {
            WindowEvent::RedrawRequested => self.pacing.frame(Instant::now()),
            WindowEvent::Focused(focused) => self.pacing.focused(*focused),
            WindowEvent::Occluded(occluded) => self.pacing.occluded(*occluded),
            _ => {}
        }
        if !matches!(event, WindowEvent::RedrawRequested) {
            self.pacing.event();
        }
        if let Some(title) = self.title.as_mut() {
            match title.event(event) {
                Some(title::Action::Play(dir, new)) => {
                    let shell = self.title.take().expect("title screen").into_shell();
                    self.play(shell, &dir, new);
                }
                Some(title::Action::SafeMode(dir)) => {
                    let shell = self.title.take().expect("title screen").into_shell();
                    self.play_with_packs(shell, &dir, None, true);
                }
                Some(title::Action::Join(connection, profile)) => self.join_lan(connection, profile),
                Some(title::Action::Quit) => event_loop.exit(),
                None => {}
            }
            return;
        }
        let Some(game) = self.game.as_mut() else { return };
        // A live benchmark ignores keyboard, pointer and focus changes so stray input
        // cannot pause it or open menus; closing the window abandons it without saving.
        if game.benchmark.is_some()
            && matches!(
                event,
                WindowEvent::KeyboardInput { .. }
                    | WindowEvent::MouseInput { .. }
                    | WindowEvent::MouseWheel { .. }
                    | WindowEvent::CursorMoved { .. }
                    | WindowEvent::ModifiersChanged(_)
                    | WindowEvent::Focused(_)
            )
        {
            return;
        }
        if matches!(
            event,
            WindowEvent::KeyboardInput { .. }
                | WindowEvent::MouseInput { .. }
                | WindowEvent::MouseWheel { .. }
                | WindowEvent::CursorMoved { .. }
        ) {
            game.frame_limit.input();
        }
        match event {
            WindowEvent::Resized(size) => game.renderer.resize(size.width, size.height),
            WindowEvent::CursorMoved { position, .. } => {
                game.cursor_px = (position.x as f32, position.y as f32);
                if game.console.open {
                    game.suggestion_hover();
                }
                game.screen_cursor_moved();
                game.menu_cursor_moved();
                if game.death.is_open() {
                    game.death_cursor_moved();
                }
                game.creative_drag();
                game.trade_dragged();
                game.screen_drag_moved();
            }
            WindowEvent::Focused(focused) => game.focus_changed(focused),
            WindowEvent::ModifiersChanged(m) => game.modifiers = m.state(),
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else { return };
                // v1.14 Track 9: the screenshot, fullscreen and debug keys
                // come before any screen.
                if game.debug_key_event(code, event.state, event.repeat) {
                    game.keys.remove(&keys::Input::Key(code));
                    return;
                }
                match event.state {
                    ElementState::Pressed => {
                        if game.console_key(&event)
                            || (game.inventory_open && !game.menu.is_open() && game.screen_key(&event))
                            || (!game.menu.is_open() && game.anvil_key(&event))
                            || game.search_key(&event)
                            || (game.inventory_open && !game.menu.is_open() && game.recipe_book_key(&event))
                        {
                            return;
                        }
                        if game.menu.is_open() {
                            match game.menu_key(&event) {
                                Some(menu::MenuAction::Quit) => self.quit_to_title(),
                                // Closed on the next frame, like the gamepad's.
                                quit @ Some(menu::MenuAction::QuitGame) => game.menu_action = quit,
                                None => {}
                            }
                            return;
                        }
                        // v0.18 Track 2: the death screen takes the keys
                        // (Tab, arrows, Enter; Escape does nothing).
                        if game.death.is_open() {
                            if game.death_key(&event) == Some(menu::MenuAction::Quit) {
                                self.quit_to_title();
                            }
                            return;
                        }
                        if !event.repeat {
                            game.on_key(code);
                        }
                        if !game.menu.is_open() && !game.console.open {
                            game.keys.insert(keys::Input::Key(code));
                        }
                    }
                    ElementState::Released => {
                        game.keys.remove(&keys::Input::Key(code));
                        if game.inventory_open && !game.menu.is_open() && game.screen_key(&event) {
                            return;
                        }
                        game.on_release(keys::Input::Key(code));
                    }
                }
            }
            WindowEvent::DroppedFile(path) => game.dropped.push(path),
            WindowEvent::MouseInput { state, button, .. } => {
                let pressed = state == ElementState::Pressed;
                let input = keys::Input::Mouse(button);
                if !pressed {
                    game.keys.remove(&input);
                }
                if game.debug_button_event(input, pressed) {
                    return;
                }
                if game.console.open {
                    // v1.8 Track 5: `ChatScreen.mouseClicked`, the left button.
                    if pressed && button == MouseButton::Left {
                        game.chat_click();
                    }
                    return;
                }
                if game.credits.is_some() {
                    if pressed {
                        game.skip_credits();
                    }
                    return;
                }
                if game.menu.is_open() {
                    match game.menu_click(button, pressed) {
                        Some(menu::MenuAction::Quit) => self.quit_to_title(),
                        quit @ Some(menu::MenuAction::QuitGame) => game.menu_action = quit,
                        None => {}
                    }
                    return;
                }
                if game.session.vitals.is_dead() {
                    // v0.18 Track 2: Java's death screen buttons.
                    if game.death.is_open() && game.death_click(button, pressed) == Some(menu::MenuAction::Quit) {
                        self.quit_to_title();
                    }
                    return;
                }
                if game.inventory_open {
                    // v1.9 Track 8: the mouse is the pointer again, and a
                    // press focuses what it lands on.
                    game.screen_mouse_used(pressed);
                    // v1.9 Track 8: the Repeat Recipe/Trade key bound to a
                    // mouse button (`mouseClicked`'s `matchesMouse`).
                    if pressed
                        && game.settings.keys.is(keys::Action::RepeatRecipeOrTrade, input)
                        && game.repeat_recipe_or_trade(false)
                    {
                        return;
                    }
                    game.screen_button(button, pressed);
                    return;
                }
                if pressed && !game.mouse_grabbed {
                    game.set_grab(true);
                    return;
                }
                if pressed {
                    game.keys.insert(input);
                    game.on_press(input);
                } else {
                    game.on_release(input);
                }
            }
            // v1.0 final F6: the open chat scrolls (`ChatScreen.mouseScrolled`).
            WindowEvent::MouseWheel { delta, .. } if game.console.open => {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y as f64,
                    MouseScrollDelta::PixelDelta(p) => p.y / 30.0,
                };
                game.chat_wheel(lines);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                if game.inventory_open {
                    game.screen_mouse_used(false);
                }
                let (right, lines) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => (x as f64, y as f64),
                    MouseScrollDelta::PixelDelta(p) => (p.x / 30.0, p.y / 30.0),
                };
                game.wheel(right, lines);
            }
            WindowEvent::RedrawRequested => {
                game.frame();
                match game.menu_action.take() {
                    Some(menu::MenuAction::Quit) => {
                        self.quit_to_title();
                        return;
                    }
                    Some(menu::MenuAction::QuitGame) => {
                        self.save_on_exit = true;
                        event_loop.exit();
                        return;
                    }
                    None => {}
                }
                if let Some(reason) = game.lan.lost.take() {
                    // v1.11 Track 2: refused before joining (a ban, the
                    // whitelist, a full server) is a failed connection.
                    let joined = game.lan.welcomed;
                    // v1.13 Track 11: this game found that its mods aren't
                    // the host's.
                    let refusal = game.lan.client.as_mut().and_then(|c| c.take_refusal());
                    self.quit_to_title();
                    if let Some(title) = self.title.as_mut() {
                        match refusal {
                            Some(found) => title.mods_differ(&found),
                            None => title.connection_error(reason, joined),
                        }
                    }
                    return;
                }
                if game.screenshot_done() || game.bench_render_done() || game.benchmark_done() {
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }

    fn device_event(&mut self, _el: &ActiveEventLoop, _id: DeviceId, event: DeviceEvent) {
        if let (Some(game), DeviceEvent::MouseMotion { delta }) = (self.game.as_mut(), event)
            && game.mouse_grabbed
            && !game.inventory_open
            && game.benchmark.is_none()
        {
            game.frame_limit.input();
            if !game.smooth.takes(delta) {
                let k = MOUSE_SENSITIVITY * game.settings.sensitivity;
                game.turn_player(delta.0 as f32 * k, delta.1 as f32 * k);
            }
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        // v1.0 R17b: macOS Command-Q arrives as a close request
        // (`mac_quit`); an exit without one (the system ending the app)
        // still saves here. Scripted captures/benchmarks only save if the
        // user explicitly quits.
        if self.save_on_exit
            && let Some(game) = &mut self.game
        {
            game.session.stats.award(voxelcraft::session::stats::Custom::LeaveGame);
            game.track_scores();
            game.get_everyone_up();
            game.close_mods();
            game.save();
            // Already logged; the game is closing, so there's no screen to show it on.
            let _ = game.save_settings();
            game.close_lan("Server closed");
        }
        if let Some(title) = &self.title {
            let _ = title.save_settings();
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if let Some(reason) = self
            .game
            .as_ref()
            .and_then(|game| game.renderer.graphics_error())
            .or_else(|| self.title.as_ref().and_then(title::Title::graphics_error))
        {
            self.graphics_error = Some(reason.to_owned());
            el.exit();
            return;
        }
        // v1.0 R17b: macOS Command-Q, held back as a close request.
        if mac_quit::take() {
            self.close_requested(el);
        }
        // Sleeps until the next frame is due; any event wakes it sooner.
        let (scene, hidden) = match (&self.game, &self.title) {
            (Some(game), _) => (game.scene(), game.renderer.hidden()),
            (None, Some(title)) => (title.scene(), title.hidden()),
            (None, None) => return,
        };
        let now = Instant::now();
        match self.pacing.due(scene, hidden, now) {
            Some(at) => el.set_control_flow(ControlFlow::WaitUntil(at)),
            None => {
                // The redraw wakes a waiting loop; a system that draws no
                // hidden windows never sends it, and is asked again later.
                el.set_control_flow(match scene {
                    pacing::Scene::Live => ControlFlow::Poll,
                    _ => ControlFlow::WaitUntil(now + pacing::HIDDEN),
                });
                if let Some(game) = &self.game {
                    game.renderer.window.request_redraw();
                }
                if let Some(title) = &self.title {
                    title.request_redraw();
                }
            }
        }
    }
}

pub(super) struct SkyState {
    daylight: f32,
    horizon: [f32; 3],
    zenith: [f32; 3],
    sun_dir: glam::Vec3,
}

/// Lighting and sky colours for a time of day.
fn seat_rider(world: &World, entities: &crate::entity::Entities, player: &mut Player, id: crate::entity::PlayerId) {
    entities.seat_player(world, player, id);
}

fn sky_state(t: f64) -> SkyState {
    let angle = (t * std::f64::consts::TAU) as f32;
    let s = angle.sin();
    let daylight = (s * 1.8 + 0.35).clamp(0.12, 1.0);
    let k = (daylight - 0.12) / 0.88;
    let glow = (-(s * 5.0).powi(2)).exp() * 0.55;
    let lerp = |a: [f32; 3], b: [f32; 3], t: f32| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t);
    SkyState {
        daylight,
        horizon: lerp(lerp(NIGHT_SKY, SKY, k), SUNSET, glow * k.max(0.3)),
        zenith: lerp(NIGHT_ZENITH, ZENITH, k),
        // Rises in the east (+X), sets in the west, tilted slightly south.
        sun_dir: glam::Vec3::new(angle.cos(), s, 0.25).normalize(),
    }
}

impl Game {
    /// Ends the game, keeping what the title screen needs.
    fn into_shell(self) -> Shell {
        let shell = self.release_world();
        voxelcraft::datapack::active::reset();
        crate::world::custom_dimension::Registry::default().install();
        shell
    }

    fn release_world(self) -> Shell {
        let Game {
            mut renderer,
            mut audio,
            settings,
            settings_path,
            session_options,
            updates,
            packs,
            pads,
            loading,
            mods,
            ..
        } = self;
        if let Some(renderer) = renderer.get_mut() {
            renderer.clear_world();
        }
        audio.leave_world();
        Shell {
            renderer,
            audio,
            settings,
            settings_path,
            session_options,
            updates,
            packs,
            gilrs: pads.into_gilrs(),
            loading,
            mods: mods.installed,
        }
    }

    fn set_grab(&mut self, grab: bool) {
        // `MouseHandler.grabMouse` wants the window active.
        let grab = grab && !self.away;
        let Some(renderer) = self.renderer.get_mut() else {
            self.mouse_grabbed = grab;
            return;
        };
        let window = &renderer.window;
        if grab {
            let ok = window
                .set_cursor_grab(CursorGrabMode::Locked)
                .or_else(|_| window.set_cursor_grab(CursorGrabMode::Confined))
                .is_ok();
            window.set_cursor_visible(!ok);
            self.mouse_grabbed = ok;
        } else {
            let _ = window.set_cursor_grab(CursorGrabMode::None);
            window.set_cursor_visible(true);
            self.mouse_grabbed = false;
        }
    }

    /// A key press during play (not a repeat): Escape, which stays fixed as
    /// in Java, then every action bound to the key.
    fn on_key(&mut self, code: KeyCode) {
        if self.credits.is_some() {
            if matches!(code, KeyCode::Escape | KeyCode::Space | KeyCode::Enter) {
                self.skip_credits();
            }
            return;
        }
        if self.menu.is_open() {
            return;
        }
        if code == KeyCode::Escape {
            // The death screen ignores Escape.
            if self.session.vitals.is_dead() {
                return;
            }
            if self.inventory_open {
                self.toggle_inventory();
            } else {
                self.open_menu();
            }
            return;
        }
        self.on_press(keys::Input::Key(code));
    }

    /// A key or mouse button pressed during play: runs every action bound
    /// to it, as Java's `KeyMapping.click` does.
    fn on_press(&mut self, input: keys::Input) {
        let bindings = self.settings.keys;
        let playing = self.keys_play();
        // v1.8 Track 7: Quick Actions and the game mode switch share G by
        // default; the Quick Actions dialog, when the data packs give one,
        // takes the press.
        let quick = bindings.actions(input).any(|a| a == keys::Action::QuickActions)
            && self.dialogs.registry.quick_action().is_some();
        for action in bindings.actions(input) {
            if self.menu.is_open() {
                break;
            }
            if quick && action == keys::Action::GameMode {
                continue;
            }
            self.press(action);
        }
        if playing {
            self.press_mod_keys(input);
        }
    }

    /// A key or mouse button let go during play.
    fn on_release(&mut self, input: keys::Input) {
        let bindings = self.settings.keys;
        if self.menu.is_open() || self.console.open || self.inventory_open || !self.mouse_grabbed {
            return;
        }
        for action in bindings.actions(input) {
            match action {
                // A toggled button ignores the release (`ToggleKeyMapping.setDown`).
                keys::Action::Attack if !self.settings.toggle_attack => self.attack_button(false),
                keys::Action::Use if !self.settings.toggle_use => self.use_button(false),
                _ => {}
            }
        }
    }

    /// One action's press, with the death screen's guards.
    fn press(&mut self, action: keys::Action) {
        use keys::Action as A;
        let dead = self.session.vitals.is_dead();
        if dead && matches!(action, A::Inventory | A::GameMode | A::Fly | A::Drop | A::Jump) {
            return;
        }
        // The hands only act in play, with the mouse captured.
        let playing = !dead && !self.inventory_open && !self.console.open && self.mouse_grabbed;
        if !playing && matches!(action, A::Attack | A::Use | A::PickBlock) {
            return;
        }
        if self.spectator_key(action, playing) {
            return;
        }
        if let Some(slot) = action.hotbar() {
            // v0.17 Track D2: over a slot of an open screen, number keys
            // swap that slot with the hotbar slot instead.
            if self.inventory_open && !dead && self.swap_under_cursor(slot) {
                return;
            }
            // v0.18 Track 4: `Minecraft.handleKeybinds` for a player with
            // infinite materials: an activator held with a hotbar key loads
            // (load first) or saves that saved hotbar instead.
            if playing && self.session.mode.is_creative() && self.lan.client.is_none() {
                let (save, load) = (self.held(A::SaveHotbar), self.held(A::LoadHotbar));
                if save || load {
                    self.hotbar_load_or_save(slot, load);
                    return;
                }
            }
            self.select(slot);
            return;
        }
        match action {
            A::Attack if self.settings.toggle_attack => self.toggled_press(true),
            A::Use if self.settings.toggle_use => self.toggled_press(false),
            A::Attack => self.attack_button(true),
            A::Use => self.use_button(true),
            A::PickBlock => self.pick_block(),
            A::Inventory => self.toggle_inventory(),
            A::Advancements if !dead && !self.inventory_open && !self.console.open => {
                let screen = advancements::Advancements::new(&self.session.advancements, None);
                self.open_menu_screen(screen);
            }
            // v1.8 Track 7: `Minecraft.handleKeybinds`' Quick Actions.
            A::QuickActions if !dead && !self.inventory_open && !self.console.open => {
                self.quick_actions();
            }
            A::Drop => self.drop_selected(self.modifiers.control_key()),
            // v1.9 Track 8: Java 26.4's Repeat Recipe/Trade key.
            A::RepeatRecipeOrTrade if self.inventory_open && !dead => {
                self.repeat_recipe_or_trade(true);
            }
            // v1.0 final track F1: over a slot of an open screen the
            // swap-hands key swaps it with the off-hand (`SWAP`, button 40).
            A::SwapHands if self.inventory_open && !dead => self.swap_slot_under_cursor(None),
            A::SwapHands if playing => {
                if self.lan.client.is_some() {
                    self.lan_command("swap");
                } else {
                    self.swap_hands();
                }
            }
            A::Chat if self.inventory_open && self.creative_chat_key() => {}
            A::Chat | A::Command if !self.inventory_open && !self.console.open => self.open_console(action == A::Chat),
            // Hardcore deaths end in spectator for good; only `/gamemode` cheats out.
            A::GameMode if self.lan.client.is_some() => self.lan_command(if self.session.mode.is_creative() {
                "/gamemode survival"
            } else {
                "/gamemode creative"
            }),
            // v1.0 R17d: as Java's F3 + N without permission (`debug.creative_spectator.error`).
            A::GameMode if self.host_level() < voxelcraft::agent::PermissionLevel::Gamemasters => {
                self.chat_line(lan::debug_line("Unable to switch game mode; no permission"));
            }
            A::GameMode if !self.hardcore => {
                let mode = match self.session.mode {
                    GameMode::Survival => GameMode::Creative,
                    GameMode::Creative | GameMode::Adventure | GameMode::Spectator => GameMode::Survival,
                };
                self.set_mode(mode);
            }
            // v1.9 Track 8: not on a screen, where R repeats a recipe or trade.
            A::Fly if self.session.player.can_fly && !self.inventory_open => {
                self.session.player.flying = !self.session.player.flying;
                self.session.player.vel = DVec3::ZERO;
            }
            // In bed with no chat open: jumping gets up.
            A::Jump if self.session.sleeping.is_some() => self.session.sleeping = None,
            // v1.0 round 2 R1: a double tap toggles creative flight in the
            // player's tick (`LocalPlayer.aiStep`'s 7-tick `jumpTriggerTime`).
            A::Jump => self.jump_pressed = true,
            // Java's `ToggleKeyMapping`: a press flips the held state.
            A::Sneak if self.settings.toggle_sneak => self.sneak_toggled = !self.sneak_toggled,
            A::Sprint if self.settings.toggle_sprint => self.sprint_toggled = !self.sprint_toggled,
            A::Vsync => {
                self.settings.vsync = !self.settings.vsync;
                self.apply_settings();
                self.show_popup(if self.settings.vsync { "VSync on" } else { "VSync off" });
            }
            A::Mute => {
                let muted = self.audio.toggle_mute();
                self.show_popup(if muted { "Sound off" } else { "Sound on" });
            }
            A::ToggleGui => self.show_hud = !self.show_hud,
            A::TogglePerspective => self.camera.cycle(),
            A::SmoothCamera if !self.inventory_open && !self.console.open => self.smooth.toggle(),
            A::Fullscreen => {
                let w = &self.renderer.window;
                self.settings.fullscreen = self.settings.fullscreen.toggled(w);
                self.settings.fullscreen.apply(w);
                self.save_settings_or_show();
            }
            A::RenderDistanceDown | A::RenderDistanceUp => {
                let step = if action == A::RenderDistanceDown { -1 } else { 1 };
                self.settings.render_distance = (self.settings.render_distance + step)
                    .clamp(settings::RENDER_DISTANCE.0, settings::RENDER_DISTANCE.1);
                self.apply_settings();
            }
            _ => {}
        }
    }

    /// Whether an action's key is down: held, or toggled on for Sneak and
    /// Sprint in Toggle mode. A table lookup per call.
    /// Java's `modifierAndOverlayIsSame`: the debug modifier and overlay
    /// keys are bound to the same key (as by default).
    fn debug_keys_shared(&self) -> bool {
        self.settings.keys.get(keys::Action::DebugModifier) == self.settings.keys.get(keys::Action::DebugOverlay)
    }

    fn held(&self, action: keys::Action) -> bool {
        match action {
            keys::Action::Sneak if self.settings.toggle_sneak => self.sneak_toggled,
            keys::Action::Sprint if self.settings.toggle_sprint => self.sprint_toggled,
            _ => self.keys.contains(&self.settings.keys.get(action)),
        }
    }

    /// Mouse wheel, `lines` up positive: Scroll Sensitivity and Discrete
    /// Scrolling (`MouseHandler.onScroll`), then the menu, the inventory's
    /// lists or the hotbar.
    fn wheel(&mut self, right: f64, lines: f64) {
        let s = &self.settings;
        let scale = |v: f64| if s.discrete_scroll && v != 0.0 { v.signum() } else { v } * s.scroll_sensitivity;
        let (right, lines) = (scale(right), scale(lines));
        if self.debug.switching() {
            // `Screen.mouseScrolled`: the switcher has no use for it.
        } else if self.menu.is_open() {
            self.menu_wheel((right as f32, lines as f32));
        } else if self.inventory_open && self.bundle_wheel(lines) {
            // v1.0 gap track 6: a hovered bundle takes the wheel first, as
            // `AbstractContainerScreen.mouseScrolled` asks its slot actions.
        } else if self.inventory_open && self.shows_palette() {
            // v0.18 Track 4: `CreativeModeInventoryScreen.mouseScrolled`
            // takes the scaled wheel as it comes.
            self.creative_wheel(lines);
        } else if self.inventory_open && matches!(self.body.container, Container::Trading(_)) {
            // v1.0 R17c: `MerchantScreen.mouseScrolled`.
            self.trade_wheel(lines);
        } else if self.inventory_open {
            // Small steps add up, as on the hotbar, so low sensitivities still scroll.
            if self.scroll != 0.0 && lines.signum() != self.scroll.signum() {
                self.scroll = 0.0;
            }
            self.scroll += lines;
            let notches = self.scroll.trunc();
            if notches != 0.0 {
                self.scroll -= notches;
                let step = if notches > 0.0 { -1 } else { 1 };
                for _ in 0..(notches.abs() as usize).min(64) {
                    self.scroll_palette(step);
                }
            }
        } else {
            // `ScrollWheelHandler`: whole notches, one slot each, keeping
            // the rest unless the direction changes.
            if self.scroll != 0.0 && lines.signum() != self.scroll.signum() {
                self.scroll = 0.0;
            }
            self.scroll += lines;
            let notches = self.scroll.trunc();
            if notches != 0.0 {
                self.scroll -= notches;
                if self.spectator_wheel(notches) {
                    return;
                }
                let step = if notches > 0.0 { 8 } else { 1 };
                self.select((self.body.actions.selected + step) % 9);
            }
        }
    }

    fn select(&mut self, slot: usize) {
        // Mining progress follows the held item (Java `sameDestroyTarget`), not the slot.
        if self.body.actions.select(slot) {
            self.session.cancel_consumption();
        }
    }

    /// A line on the host's action bar (v1.14 Track 7: the item's name has
    /// a line of its own, `view::HeldName`).
    fn show_popup(&mut self, text: &str) {
        self.view.bar.show(voxelcraft::text::Text::plain(capitalize(text)));
    }

    /// Sneaking with something in either hand builds against containers and
    /// beds instead of using them (`interaction::skips_block_use`).
    fn sneak_building(&self) -> bool {
        self.held(keys::Action::Sneak)
    }

    /// The single entry point for hurting the player (falls, drowning,
    /// mobs, ...), through protection enchantments. `amount` is in half
    /// hearts; `cause` completes the death
    /// message "Player <cause>", e.g. "drowned" or "was slain by a zombie".
    /// Returns the damage actually taken: zero in creative, while dead, or
    /// when absorbed by the 0.5 s hurt immunity that follows each hit (a
    /// stronger hit within it only deals the difference).
    pub(crate) fn damage_player(
        &mut self,
        amount: f32,
        cause: impl Into<voxelcraft::simulation::damage::Cause>,
    ) -> f32 {
        self.hurt_player(amount, cause.into(), false).1
    }

    /// [`Game::damage_player`], through armor points too when `armored`.
    /// The hurt cooldown sees `amount` before armor and the armor's
    /// enchantments, as Java's `hurtServer` does (v1.0 gap Track 8d).
    /// Returns what armor wears by (zero for `#bypasses_armor` damage or
    /// unarmored) and the damage taken.
    fn hurt_player(&mut self, amount: f32, cause: voxelcraft::simulation::damage::Cause, armored: bool) -> (f32, f32) {
        // Java's `Player.isInvulnerableTo` for the fall, fire and drowning rules.
        if self.gamerules.damage_immunity().blocks(cause) {
            return (0.0, 0.0);
        }
        self.session.expect_hit(cause);
        let invulnerable = self.session.mode.invulnerable();
        let (points, toughness) = self.session.armor();
        let inv = &self.session.inventory;
        let mut worn = false;
        let (landed, taken) = self.session.vitals.hurt(amount, cause, invulnerable, |a| {
            let a = if armored {
                let (reduced, w) = voxelcraft::simulation::damage::after_armor(a, cause, points, toughness);
                worn = w;
                reduced
            } else {
                a
            };
            crate::enchant::protect(a, &inv.armor, cause)
        });
        let wear = if worn { landed } else { 0.0 };
        if taken > 0.0 {
            // A stronger hit inside the immunity window keeps the hurt direction, as Java skips it.
            if self.session.vitals.last_hit_fresh() {
                self.session.player.animation.hurt_direction = 0.0;
            }
            self.session.sleeping = None;
            // `Player.getHurtSound` by damage type (R16: the drowning, fire,
            // freezing and berry bush cries have their own events).
            use voxelcraft::event_cues::Cue as C;
            use voxelcraft::simulation::damage::DamageType as T;
            let own = match cause.kind {
                T::OnFire => Some(C::PlayerHurtOnFire),
                T::Drown => Some(C::PlayerHurtDrown),
                T::SweetBerryBush => Some(C::PlayerHurtSweetBerryBush),
                T::Freeze => Some(C::PlayerHurtFreeze),
                _ => None,
            };
            // R16b: `LivingEntity.hurtServer`: a lethal hit plays no hurt
            // cry; the death sound (or the totem) follows below.
            match own {
                _ if self.session.vitals.is_dead() => {}
                Some(cue) => self.audio.play_event(cue, None, None),
                None => self.audio.play(crate::audio::sounds::Sound::Hurt, None, 0.9, (0.92, 1.05)),
            }
        }
        let saved =
            taken > 0.0 && self.session.vitals.is_dead() && self.session.totem_saves(self.body.actions.selected);
        // v1.0 R2: `onMobHurt` at the hit (Infested's silverfish), after a
        // totem and before the death step.
        self.session.settle_effect_hooks(&mut self.mobs.entities);
        if saved {
            // Entity event 35's sound and particles come from the world
            // ([`World::player_totem`]), for everyone near.
            return (wear, taken);
        }
        if taken > 0.0 && self.session.vitals.is_dead() {
            // R16b: `makeSound(getDeathSound())`: `entity.player.death`.
            self.audio.play_event(voxelcraft::event_cues::Cue::PlayerDeath, None, None);
            self.on_death();
        }
        (wear, taken)
    }

    /// [`Game::damage_player_armored`] for an attack that comes from a place,
    /// `toward` being the horizontal direction from the player to its source:
    /// a raised shield facing it stops the hit (and its knockback).
    pub(crate) fn damage_player_from(
        &mut self,
        amount: f32,
        cause: impl Into<voxelcraft::simulation::damage::Cause>,
        toward: Option<glam::DVec3>,
    ) -> f32 {
        self.damage_player_shielded(amount, cause, toward, 0.0).0
    }

    /// v1.0 second gap round R3: [`Game::damage_player_from`] for a living
    /// attacker whose weapon `disables` blocking (a mob's axe), returning
    /// the damage taken and whether a shield stopped the hit. The shield's
    /// block, disable and break sounds are Java's (`item.shield.block`,
    /// `item.shield.break`).
    pub(crate) fn damage_player_shielded(
        &mut self,
        amount: f32,
        cause: impl Into<voxelcraft::simulation::damage::Cause>,
        toward: Option<glam::DVec3>,
        disables: f32,
    ) -> (f32, bool) {
        let cause = cause.into();
        let mut amount = amount;
        if let Some(toward) = toward {
            let slot = self.body.actions.selected;
            self.session.expect_hit(cause);
            let hit = self.session.shield_intercept_by(slot, amount, toward, disables);
            if hit.blocked {
                self.session.report_blocked(cause);
                self.session.shield_sounds(hit, &mut self.mobs.entities);
                if hit.broke {
                    self.show_popup("Shield broke");
                }
                if hit.stopped() {
                    return (0.0, true);
                }
                amount = hit.left;
            }
        }
        (self.damage_player_armored(amount, cause), false)
    }

    /// Hurts the player through their armor (mobs, arrows, blasts, lava),
    /// wearing it down when the hit lands; `#bypasses_armor` damage keeps its
    /// full amount and wears nothing (`getDamageAfterArmorAbsorb`).
    pub(crate) fn damage_player_armored(
        &mut self,
        amount: f32,
        cause: impl Into<voxelcraft::simulation::damage::Cause>,
    ) -> f32 {
        let cause = cause.into();
        let (wear, taken) = self.hurt_player(amount, cause, true);
        // `hurtArmor` wears by what landed (a stronger hit's excess); fire
        // spares netherite (v1.0 second gap round R3).
        if taken > 0.0 && wear > 0.0 && self.session.mode.is_survival() {
            for item in self.session.inventory.wear_armor_by(wear, cause.kind) {
                self.show_popup(&format!("{} broke", capitalize(item.name())));
                self.audio.play_event(voxelcraft::event_cues::Cue::ItemBreak, None, None);
            }
        }
        taken
    }

    /// Releases the mouse and stops all actions for the death screen, and
    /// takes the shared death step (drops unless spectating or
    /// `keepInventory`, as every adapter does).
    fn on_death(&mut self) {
        // v1.0 gap Track 8f: `ServerPlayer.die` names the killer and, with
        // `show_death_messages`, sends the message to every player's chat.
        // v1.0 gap Track 8g: any attacker, mob or player, as Java names them.
        let attacker =
            self.session.vitals.killer.as_ref().and_then(|k| self.attacker(k.owner, &self.player_attackers()));
        self.session.vitals.name_killer(|_| attacker);
        if self.gamerules.bool("show_death_messages") {
            // v1.5 Track 2: the name with its team's prefix and suffix.
            let name = self.display_name(&self.lan.profile);
            let line = crate::simulation::death_message::line(&name, self.session.vitals.death.as_deref());
            log::info!("{line}");
            // A LAN guest's death goes out from the host, which runs it,
            // as the team's death message visibility allows.
            if self.lan.client.is_none() {
                let profile = self.lan.profile.clone();
                self.announce_death(&profile, &line);
            }
        }
        self.enter_death();
    }

    /// v1.0 gap Track 8g: every player as a death message names them: their
    /// profile name and their main-hand item's custom name.
    pub(super) fn player_attackers(
        &self,
    ) -> std::collections::BTreeMap<crate::entity::PlayerId, voxelcraft::simulation::death_message::Attacker> {
        use voxelcraft::simulation::death_message::Attacker;
        let weapon = |stack: Option<crate::inventory::Stack>| stack.and_then(|s| s.name.as_str().map(str::to_string));
        // v1.5 Track 2: names with their team's prefix and suffix.
        let host = Attacker {
            name: self.display_name(&self.lan.profile),
            weapon: weapon(self.session.inventory.get(self.body.actions.selected)),
            alive: !self.session.vitals.is_dead(),
        };
        std::iter::once((crate::entity::PlayerId::HOST, host))
            .chain(self.agents.players.iter().map(|(name, b)| {
                let a = Attacker {
                    name: self.display_name(name),
                    weapon: weapon(b.agent.session.inventory.get(b.agent.selected)),
                    alive: !b.agent.session.vitals.is_dead(),
                };
                (b.id, a)
            }))
            .collect()
    }

    /// v1.0 gap Track 8g: `owner` as a death message names them: a player
    /// from `players`, a mob by its custom name or its kind's Java name
    /// with its main-hand item's custom name (None once it's gone).
    pub(super) fn attacker(
        &self,
        owner: crate::entity::trident::Owner,
        players: &std::collections::BTreeMap<crate::entity::PlayerId, voxelcraft::simulation::death_message::Attacker>,
    ) -> Option<voxelcraft::simulation::death_message::Attacker> {
        match owner {
            crate::entity::trident::Owner::Player(id) => players.get(&id).cloned(),
            crate::entity::trident::Owner::Mob(uid) => self.mobs.entities.attacker(uid),
        }
    }

    /// The death screen's side of [`Game::on_death`], also for a player
    /// loaded dead (whose death was announced when it happened).
    fn enter_death(&mut self) {
        // `ServerPlayer.die` stores `lastDeathLocation` before an immediate
        // or hardcore respawn can clear the dead state.
        self.session.record_death(&self.world);
        let grid = self.craft.take_all();
        self.session.die(&mut self.mobs.entities, self.gamerules.bool("keep_inventory"), grid);
        // Apply the death policy before closing the screen. In particular,
        // an overflowing cursed input must not escape as a normal toss.
        if self.inventory_open {
            self.toggle_inventory();
        }
        // `ThrownEnderpearl.tick` sees the dead owner before any respawn.
        if self.gamerules.bool("ender_pearls_vanish_on_death") {
            self.mobs.entities.discard_pearls_of_dead(|owner| owner == crate::entity::PlayerId::HOST);
        }
        // v0.18 Track 2: Java's client respawns at once when the game rule
        // hides the death screen (`shouldShowDeathScreen`), in Hardcore
        // too, where the respawn then makes the player a spectator;
        // otherwise the death screen offers Respawn or Spectate World.
        let immediate = self.gamerules.bool("immediate_respawn");
        // An immediate respawn keeps the mouse; the death screen frees it.
        if !immediate {
            self.set_grab(false);
        }
        self.keys.clear();
        // Java's `resetToggleKeys`.
        self.sneak_toggled = false;
        self.sprint_toggled = false;
        self.view.distortion.reset();
        // v1.0 gap Track 8b: the respawned player is a new `ServerPlayer`,
        // with no portal count or cooldown.
        self.portal = Default::default();
        self.portal_seen = false;
        self.portal_cooldown = 0.0;
        self.body.left_held = false;
        self.body.right_held = false;
        self.jump_pressed = false;
        self.body.mine_pressed = false;
        self.body.actions.reset();
        if immediate {
            self.respawn_due = true;
        }
    }

    /// Runs the immediate respawn a death asked for, once the step that
    /// killed the player (a tick, a save's settling) is over.
    fn respawn_if_due(&mut self) {
        if std::mem::take(&mut self.respawn_due) && self.session.vitals.is_dead() {
            self.respawn_from_death();
            // A teleport: the camera snaps instead of gliding from the death spot.
            self.previous_eye = self.session.player.eye();
        }
    }

    /// Takes the mouse back after a respawn, unless a menu, the console or
    /// a scripted run has it.
    fn grab_after_respawn(&mut self) {
        if !self.menu.is_open()
            && !self.console.open
            && self.credits.is_none()
            && self.screenshot.is_none()
            && self.benchmark.is_none()
            && self.bench_render.is_none()
        {
            self.set_grab(true);
        }
    }

    /// Back to the bed or world spawn through the shared respawn step.
    fn respawn(&mut self) {
        if self.lan.client.is_some() {
            self.lan_command("respawn");
            return;
        }
        let keep_inventory = self.gamerules.bool("keep_inventory");
        // An ordinary local respawn loads the bed immediately. Anchors and
        // changes of level wait for the arrival, as does a death in transit.
        let here = self.session.player.pos;
        if self.arrival.is_none()
            && self.session.spawn_anchor.is_none()
            && self.session.respawn_dimension(self.world_spawn_dimension) == self.dimension
        {
            if let Some((at, yaw, missing)) = self.respawn_point_of(&lan::PlayerRef::Host) {
                if missing {
                    self.show_popup(dimension::NO_RESPAWN_BLOCK);
                }
                self.session.respawn(at, yaw, keep_inventory);
                self.grab_after_respawn();
                return;
            }
            // The missing block was forgotten. Go on to the global spawn.
            self.show_popup(dimension::NO_RESPAWN_BLOCK);
        }
        let (to, arrival) = self.respawn_trip(true);
        self.session.respawn(here, voxelcraft::session::DEFAULT_SPAWN_YAW, keep_inventory);
        self.switch_dimension(to, arrival);
        self.grab_after_respawn();
    }

    fn set_mode(&mut self, mode: GameMode) {
        self.session.set_mode(mode);
        self.body.actions.reset();
        self.session.cancel_consumption();
        self.show_popup(&format!("{} mode", capitalize(mode.name())));
    }

    /// A mouse button on an open screen, or (v1.9 Track 8) the keyboard's
    /// Enter or Space standing for one on the focused element.
    fn screen_button(&mut self, button: MouseButton, pressed: bool) {
        // Java's container screens close on the inventory key, even when
        // it's a mouse button.
        if pressed && self.settings.keys.is(keys::Action::Inventory, keys::Input::Mouse(button)) {
            self.toggle_inventory();
        } else if pressed && self.begin_screen_drag(button) {
        } else if pressed && button == MouseButton::Middle && (self.shows_palette() || self.session.mode.is_creative())
        {
            self.creative_clone();
        } else if pressed {
            // v1.0 R17c: the merchant's scroll bar (Java takes any button there).
            self.trade_press();
            self.note_screen_click(button);
            self.inventory_click(button == MouseButton::Right);
        } else if button == MouseButton::Left && self.creative_release() {
            self.creative.dragging = false;
        } else {
            self.screen_release(button);
            self.trade_drag = false;
            if button == MouseButton::Left {
                self.creative.dragging = false;
            }
        }
    }

    /// Open or close the inventory, clearing queued input on entry and returning crafting stacks on exit.
    fn toggle_inventory(&mut self) {
        if self.lan.client.is_some() {
            self.lan_command(if self.inventory_open { "close" } else { "inventory" });
            return;
        }
        if !self.inventory_open
            && self.body.container == Container::Inventory
            && let Some(id) = self.mobs.entities.ridden_store(self.session.player.vehicle)
        {
            self.body.container = Container::Minecart(id);
        }
        self.inventory_open = !self.inventory_open;
        if self.inventory_open {
            // v0.18 Track 4: Java's search box has focus only on the search
            // tab, and reopening the screen clears it (`init`'s `selectTab`).
            let creative = self.session.mode == GameMode::Creative && self.body.container == Container::Inventory;
            self.search.focused = creative && self.creative.kind() == voxelcraft::creative::Kind::Search;
            if creative {
                self.search.query.clear();
                self.creative.dragging = false;
                self.creative.scroll = 0.0;
            }
            self.search.selected = false;
            self.set_grab(false);
            self.keys.clear();
            self.body.left_held = false;
            self.body.right_held = false;
            self.jump_pressed = false;
            self.body.mine_pressed = false;
            self.body.actions.reset();
            self.session.cancel_mining();
            self.session.cancel_consumption();
        } else {
            if let Container::Chest(pos) = self.body.container {
                self.close_ender_chest(pos);
            }
            self.session.close_menu(&mut self.mobs.entities, &mut self.craft);
            self.screen_mouse = Default::default();
            self.trade_drag = false;
            self.body.container = Container::Inventory;
            self.set_grab(true);
        }
    }

    /// Right-click on a crafting table: its 3x3 grid with the inventory.
    fn open_crafting_table(&mut self, pos: IVec3) {
        if self.inventory_open {
            return;
        }
        self.craft = crate::crafting::Grid::new(3);
        self.body.container = Container::CraftingTable(Some(pos));
        self.toggle_inventory();
    }

    /// Right-click on a furnace: its input, fuel and output with the inventory.
    fn open_furnace(&mut self, pos: IVec3) {
        if self.inventory_open || self.world.furnace(pos).is_none() {
            return;
        }
        self.body.container = Container::Furnace(pos);
        self.toggle_inventory();
    }

    /// Right-click on a brewing stand: its bottles, ingredient and fuel.
    fn open_brewing(&mut self, pos: IVec3) {
        if self.inventory_open || self.world.brewing_stand(pos).is_none() {
            return;
        }
        self.body.container = Container::Brewing(pos);
        self.toggle_inventory();
    }

    fn inventory_click(&mut self, right: bool) {
        if self.lan.client.is_some() {
            // Search, the recipe book and its paging are local views; slots and tossing go to the host.
            if self.search_click() {
                return;
            }
            // The creative tabs and scrollbar are a local view too.
            if self.shows_palette() && self.creative_press(right) {
                return;
            }
            if self.recipe_book_click(right) {
                return;
            }
            if self.session.inventory.cursor.is_some() && self.cursor_off_panel() {
                self.lan_click(lan::LAN_OUTSIDE_SLOT, right, false, None);
                return;
            }
            if let Some(slot) = self.slot_under_cursor() {
                self.recipe_slot_clicked(slot);
            }
            let hovered = self.slot_under_cursor();
            if let Some(slot) = hovered.and_then(lan::encode_slot) {
                let shift = self.modifiers.shift_key();
                let selected = hovered.and_then(|h| self.bundle_selected_at(h)).filter(|_| !shift);
                self.lan_click(slot, right, shift, selected);
                // The host's answer arrives later; Java clears the selection
                // on every click but a stack going in, which the guest
                // can't tell yet, so it clears it.
                self.bundle_selection = None;
            }
            return;
        }
        if self.search_click() {
            return;
        }
        if self.shows_palette() && self.creative_press(right) {
            return;
        }
        if self.throw_cursor(right) {
            return;
        }
        if self.recipe_book_click(right) {
            return;
        }
        let slot = self.slot_under_cursor();
        if let Some(slot) = slot {
            self.recipe_slot_clicked(slot);
            self.audio.ui_click();
        }
        // v0.18 Track 4: in an item tab, shift-clicking the hotbar deletes
        // the stack (`ItemPickerMenu.quickMoveStack`).
        if self.shows_palette()
            && self.modifiers.shift_key()
            && self.creative.kind() != voxelcraft::creative::Kind::Inventory
            && let Some(hud::SlotRef::Inventory(i)) = slot
            && i < 9
        {
            self.session.inventory.slots[i] = None;
            return;
        }
        // Creative cells take shift with a stack held too (filling it).
        let creative_cell = matches!(slot, Some(hud::SlotRef::Palette(_) | hud::SlotRef::Destroy));
        if self.modifiers.shift_key() && (self.session.inventory.cursor.is_none() || creative_cell) {
            if let Some(slot) = slot {
                self.quick_move(slot, right);
            }
            // `BundleMouseActions.onSlotClicked`: a quick move clears it.
            self.bundle_selection = None;
            return;
        }
        if let Some(slot) = slot {
            self.click_slot(slot, right);
        }
    }

    /// Runs `f` on the host's open screen and resolves what it requests.
    fn with_screen<R>(&mut self, f: impl FnOnce(&mut screen::Screen) -> R) -> R {
        let mut s = screen::Screen {
            session: &mut self.session,
            container: &mut self.body.container,
            craft: &mut self.craft,
            world: &mut self.world,
            entities: &mut self.mobs.entities,
            audio: &mut self.audio,
            requests: Vec::new(),
            limited_crafting: self.gamerules.bool("limited_crafting"),
        };
        let result = f(&mut s);
        // v1.1 Track 5 (BLD-02a): a hand edit ends the book's recipe hint.
        s.craft.forget_stale_hint();
        let mut close = false;
        for request in std::mem::take(&mut s.requests) {
            match request {
                screen::Request::Close => close = true,
            }
        }
        if close && self.inventory_open {
            self.toggle_inventory();
        }
        result
    }

    fn click_slot(&mut self, slot: hud::SlotRef, right: bool) {
        let selected = self.bundle_selected_at(slot);
        let click = self.with_screen(|s| s.click_slot_selected(slot, right, selected));
        self.bundle_clicked(click);
    }

    fn quick_move(&mut self, slot: hud::SlotRef, right: bool) {
        // `lastQuickMoved`, for a shift double-click.
        self.screen_mouse.last_quick_moved = self.slot_stack(slot);
        self.with_screen(|s| s.quick_move_with(slot, right));
    }

    /// Scrolls a workstation's list by whole rows (the creative screen
    /// scrolls in `creative_wheel`).
    fn scroll_palette(&mut self, rows: i32) {
        self.scroll_work_list(rows);
    }

    /// v0.18 Track 4: a middle click on the creative screen
    /// (`ContainerInput.CLONE`): a full stack of what's under the pointer
    /// onto an empty cursor.
    fn creative_clone(&mut self) {
        if self.lan.client.is_some() {
            // v1.13 Track 4: the host answers a click on a mod's menu.
            if let Container::Mod(_) = self.body.container
                && let Some(code) = self.slot_under_cursor().and_then(lan::encode_slot)
            {
                self.lan_command(&format!("slot_clone {code}"));
            }
            return;
        }
        if let (Container::Mod(_), Some(slot)) = (self.body.container, self.slot_under_cursor()) {
            self.with_screen(|s| s.clone_slot(slot));
            return;
        }
        // `CLONE` takes any slot's stack for a player with infinite
        // materials (v1.0 final track F1: every screen, not only the
        // creative one).
        let stack = self.slot_under_cursor().and_then(|slot| self.slot_stack(slot));
        voxelcraft::creative::clone(&mut self.session.inventory.cursor, stack);
    }

    /// A frozen game's carts and boats stand still but for those with a
    /// player aboard.
    fn ride_minecarts(&mut self, input: crate::player::MoveInput) {
        // v1.11 Track 0: a dedicated server has no host riding or pushing,
        // and a host a desktop save left seated rides nothing there.
        let host = self.host_here();
        for m in &mut self.mobs.entities.mobs {
            if let Some(s) = &mut m.mount
                && let Some(id) = s.rider
            {
                let alive = if id == crate::entity::PlayerId::HOST {
                    host && !self.session.vitals.is_dead()
                } else {
                    self.agents
                        .players
                        .values()
                        .any(|b| b.active && b.agent.session.id == id && !b.agent.session.vitals.is_dead())
                };
                if !alive {
                    s.rider = None;
                }
            }
        }
        if host {
            self.mobs.entities.mount_input(
                crate::entity::PlayerId::HOST,
                &self.session.player,
                input,
                &self.session.inventory,
                self.body.actions.selected,
            );
        }
        let mut wish = Vec::new();
        // v1.5 Track 2: `EntitySelector.pushableBy`: a team's collision rule
        // decides whether its players push (and are pushed by) minecarts,
        // which are on no team.
        let pushes = |board: &voxelcraft::scoreboard::Scoreboard, name: &str| board.pushes(Some(name), None);
        if host
            && self.session.player.vehicle.is_none()
            && self.session.mode != GameMode::Spectator
            && pushes(&self.scoreboard, &self.lan.profile)
        {
            // `AbstractMinecart.push`: the player gets a quarter of its push back.
            let back = self.mobs.entities.push_carts(self.session.player.pos, self.session.player.collision_shape());
            self.session.player.vel += back * 20.0;
        }
        for (_, bot) in self.agents.players.iter_mut().filter(|(name, b)| {
            b.active
                && b.agent.session.player.vehicle.is_none()
                && b.agent.session.mode != GameMode::Spectator
                && pushes(&self.scoreboard, name)
        }) {
            let player = &mut bot.agent.session.player;
            let back = self.mobs.entities.push_carts(player.pos, player.collision_shape());
            player.vel += back * 20.0;
        }
        let rider =
            |player: &crate::player::Player, input: crate::player::MoveInput| crate::entity::minecart::RiderInput {
                push: player.ride_push(input),
                keys: crate::entity::minecart::boat::Keys::from_move(input.forward, input.right),
            };
        if host && self.session.player.vehicle.is_some() {
            wish.push((crate::entity::PlayerId::HOST, rider(&self.session.player, input)));
        }
        // v1.0 R15b (ENV-01b): `rideTick`'s `handsBusy`, cleared off a boat.
        if host {
            self.session.player.hands_busy = self.mobs.entities.hands_busy(crate::entity::PlayerId::HOST, &input);
        }
        for bot in self.agents.players.values_mut().filter(|b| b.active) {
            let input = bot.agent.movement_input();
            bot.agent.session.player.hands_busy = self.mobs.entities.hands_busy(bot.agent.session.id, &input);
        }
        for bot in self.agents.players.values().filter(|b| b.active && b.agent.session.player.vehicle.is_some()) {
            wish.push((bot.agent.session.id, rider(&bot.agent.session.player, bot.agent.movement_input())));
        }
        self.mobs.entities.tick_carts(&mut self.world, &wish, !self.tick_rate.runs_normally());
        // v1.0 Track 7: a boat's turn carries its riders' heading with it.
        if host {
            self.mobs.entities.turn_boat_rider(&mut self.session.player, crate::entity::PlayerId::HOST);
        }
        for bot in self.agents.players.values_mut().filter(|b| b.active) {
            let id = bot.agent.session.id;
            self.mobs.entities.turn_boat_rider(&mut bot.agent.session.player, id);
        }
        self.world.refresh_frame_signals(self.mobs.entities.frame_signals());
        if host {
            seat_rider(&self.world, &self.mobs.entities, &mut self.session.player, crate::entity::PlayerId::HOST);
        }
        let ids: Vec<_> = self
            .agents
            .players
            .values()
            .filter(|b| b.active)
            .map(|b| (b.agent.session.id, b.agent.session.player.vehicle))
            .collect();
        for (id, vehicle) in ids {
            if vehicle.is_none() {
                continue;
            }
            if let Some(bot) = self.agents.players.values_mut().find(|b| b.agent.session.id == id) {
                seat_rider(&self.world, &self.mobs.entities, &mut bot.agent.session.player, id);
            }
        }
    }

    fn play_notes(&mut self) {
        self.play_shulker_sounds();
        self.play_lid_sounds();
        let notes = std::mem::take(&mut self.world.notes);
        for (pos, pitch, instrument) in notes {
            // v0.16 Track C: a head above imitates its mob at pitch 1.
            if let Some(sound) = mobs::head_note(crate::world::gadgets::Instrument::from_u8(instrument)) {
                self.audio.play(sound, Some(pos.as_dvec3() + glam::DVec3::splat(0.5)), 1.0, (1.0, 1.0));
                continue;
            }
            let sound = crate::audio::sounds::Sound::Note(crate::world::gadgets::Instrument::from_u8(instrument));
            let hz = crate::world::gadgets::pitch_hz(pitch);
            self.audio.play(sound, Some(pos.as_dvec3() + glam::DVec3::splat(0.5)), 1.0, (hz, hz));
        }
        // v1.1 Track 5: a player head's `note_block_sound`, at pitch 1, when
        // the game has a sound for that Java event (Java's client plays
        // nothing for an event it doesn't know either).
        for (pos, id) in std::mem::take(&mut self.world.custom_notes) {
            let event = id.strip_prefix("minecraft:").unwrap_or(id);
            let at = Some(pos.as_dvec3() + glam::DVec3::splat(0.5));
            if let Some(cue) = voxelcraft::event_cues::Cue::from_event(event) {
                self.audio.play_event_at(cue, at, Some(crate::audio::SoundSource::Records), 1.0);
            } else if let Some(sound) =
                crate::audio::sounds::Sound::all().find(|s| s.java_event().as_deref() == Some(event))
            {
                self.audio.play_in(crate::audio::SoundSource::Records, sound, at, 1.0, (1.0, 1.0));
            }
        }
        for (pos, sound) in self.world.take_sculk_sounds() {
            use crate::audio::sounds::Sound;
            use crate::world::sculk::{SculkCue as C, SculkSound as S};
            let (sound, gain, pitch) = match sound {
                S::Clicking => (Sound::Sculk(C::Clicking), 1.0, (0.8, 1.0)),
                S::ClickingStop => (Sound::Sculk(C::ClickingStop), 1.0, (0.8, 1.0)),
                S::Resonate(p) => (Sound::Sculk(C::Resonate), 1.0, (p, p)),
                S::Bloom => (Sound::Sculk(C::Bloom), 1.0, (0.6, 1.0)),
                S::Spread => (Sound::Sculk(C::Spread), 1.0, (1.0, 1.0)),
                S::Grow => (Sound::Sculk(C::Grow), 1.0, (1.0, 1.0)),
                // Level event 3007: volume 2, pitch 0.6–1.0.
                S::Shriek => (Sound::Sculk(C::Shriek), 1.0, (0.6, 1.0)),
                S::WardenReply(level) => match voxelcraft::entity::warden::Cue::reply(level) {
                    Some(cue) => (Sound::Warden(cue), 1.0, (1.0, 1.0)),
                    None => continue,
                },
            };
            self.audio.play(sound, Some(pos), gain, pitch);
        }
        // Playing records: original tunes through the note voices
        // (`SoundSource::Records`). v1.0 final Track F4: as Java's
        // `forJukeboxSong` (volume 4, linear attenuation), heard to 64 blocks.
        // v1.7 Track 4 (DEF-05): a record a resource pack changed plays the
        // pack's choice instead, until its jukebox stops.
        // A pack stream belongs to the jukebox in this particular level.
        // Guests still get the notes through their level's own LAN tap.
        let host_here = !self.unattended;
        let here = self.dimension;
        let viewed = self.audio.listens_to(here);
        for (pos, song) in self.world.records_started.iter().filter(|_| viewed) {
            let id = crate::world::jukebox::SONGS[(*song).min(crate::world::jukebox::SONGS.len() - 1)].id;
            self.pack_records.retain(|&key| key != (here, *pos));
            if self.audio.start_record(*pos, id) {
                self.pack_records.push((here, *pos));
            }
        }
        let world = &self.world;
        let audio = &mut self.audio;
        self.pack_records.retain(|&(level, p)| {
            if !audio.listens_to(level) {
                return false;
            }
            if level != here || world.jukebox(p).is_some_and(|j| j.playing.is_some()) {
                return true;
            }
            audio.stop_record(p);
            false
        });
        for note in std::mem::take(&mut self.world.records) {
            let sound = crate::audio::sounds::Sound::Disc(crate::world::gadgets::Instrument::from_u8(note.instrument));
            let hz = crate::world::gadgets::pitch_hz(note.pitch);
            let at = Some(note.pos.as_dvec3() + glam::DVec3::splat(0.5));
            // A record the packs replaced plays its stream here; LAN guests
            // still get the notes the tap feeds them.
            if self.pack_records.contains(&(here, note.pos)) {
                self.audio.tap_only(sound, at, note.gain, (hz, hz));
            } else {
                self.audio.play(sound, at, note.gain, (hz, hz));
            }
        }
        // Level event 1010: "Now Playing" for players within 64 blocks.
        for (pos, song) in std::mem::take(&mut self.world.records_started) {
            let near = |p: DVec3| p.distance_squared(pos.as_dvec3()) <= 64.0 * 64.0;
            let line = voxelcraft::text::Text::plain(now_playing(song));
            if host_here && near(self.session.player.pos) {
                self.view.bar.now_playing(line.clone());
            }
            // v1.14 Track 7: and in every split-screen player's own view, or
            // on a guest's own screen.
            for (name, bot) in self.agents.players.iter_mut().filter(|(_, b)| b.active && b.dimension.is_none()) {
                if near(bot.agent.session.player.pos) {
                    bot.view.bar.now_playing(line.clone());
                    self.lan.show_to(name, serde_json::json!(["nowplaying", song]));
                }
            }
        }
        // v1.0 second gap round R15: the world's own sounds (anvils landing
        // and breaking).
        for (pos, cue) in self.world.take_env_cues() {
            self.audio.env(cue, Some(pos.as_dvec3() + glam::DVec3::splat(0.5)));
            // R15c: level event 1502's smoke.
            if cue == voxelcraft::env_cues::Cue::RedstoneTorchBurnout {
                use crate::particles::{Event, Request};
                self.world.particles.push(Request::event(pos, Event::TorchBurnout, 0));
            }
        }
        // Level event 1043, `BOOK_PAGE_TURN`: a lectern's page turned.
        for voxelcraft::world::workstations::PageTurn(pos) in std::mem::take(&mut self.world.page_turns) {
            // v1.0 second gap round R15: its own sound.
            let at = pos.as_dvec3() + glam::DVec3::splat(0.5);
            self.audio.play_event(voxelcraft::event_cues::Cue::BookPageTurn, Some(at), None);
        }
        // v0.16 Track A: level events 1033 and 1034 (`CHORUS_FLOWER_GROW`
        // and `CHORUS_FLOWER_DEATH`, `BLOCKS`, 1, 1; R16: their own events).
        for event in std::mem::take(&mut self.world.chorus_events) {
            use crate::world::end_blocks::ChorusEvent;
            use voxelcraft::event_cues::Cue as C;
            let (cell, cue) = match event {
                ChorusEvent::Grew(cell) => (cell, C::ChorusFlowerGrow),
                ChorusEvent::Died(cell) => (cell, C::ChorusFlowerDeath),
            };
            self.audio.play_event(cue, Some(cell.as_dvec3() + glam::DVec3::splat(0.5)), None);
        }
        // v1.0 Track 5: Soul Speed's escaping souls, at volume 0.6.
        for (pos, pitch) in std::mem::take(&mut self.world.soul_sounds) {
            self.audio.play(crate::audio::sounds::Sound::SoulEscape, Some(pos), 0.6, (pitch, pitch));
        }
        // R4: the world's own block sounds, by Java event: the building
        // blocks' cues where there is one, the shared door sound for the
        // other doors, trapdoors and gates (pitch `0.9 + 0.1 x random`).
        // v1.1 Track 5: locks refusing players (`block.chest.locked`).
        for at in std::mem::take(&mut self.world.lock_sounds) {
            let cue = voxelcraft::event_cues::Cue::ChestLocked;
            self.audio.play_event(cue, Some(at), Some(crate::audio::SoundSource::Blocks));
        }
        for (cell, event) in std::mem::take(&mut self.world.event_sounds) {
            let at = Some(cell.as_dvec3() + glam::DVec3::splat(0.5));
            let source = crate::audio::SoundSource::Blocks;
            if let Some(cue) = crate::audio::building::Cue::ALL.into_iter().find(|c| c.event() == event) {
                let pitch = if event.contains("door") { (0.9, 1.0) } else { (1.0, 1.0) };
                self.audio.play_in(source, crate::audio::sounds::Sound::Building(cue), at, 1.0, pitch);
            } else if let Some(cue) = voxelcraft::event_cues::Cue::from_event(event) {
                // R16: each block set's own door, trapdoor and gate events.
                self.audio.play_event(cue, at, Some(source));
            } else if event.ends_with(".open") || event.ends_with(".close") {
                let sound = crate::audio::sounds::Sound::Door(event.ends_with(".open"));
                self.audio.play_in(source, sound, at, 1.0, (0.9, 1.0));
            }
        }
        for (pos, sound) in std::mem::take(&mut self.world.trip_sounds) {
            // R16c: the hook's own events (`TripWireHookBlock.emitState`),
            // at Java's volume 0.4 and pitch (the shared click before).
            use crate::world::gadgets::TripSound as T;
            use voxelcraft::event_cues::Cue as C;
            let cue = match sound {
                T::ClickOn => C::TripwireClickOn,
                T::ClickOff => C::TripwireClickOff,
                T::Attach => C::TripwireAttach,
                T::Detach => C::TripwireDetach,
            };
            self.audio.play_event(cue, Some(pos.as_dvec3() + glam::DVec3::splat(0.5)), None);
        }
    }

    fn open_vehicle(&mut self, id: u32) {
        if !self.inventory_open {
            self.body.container = Container::Minecart(id);
            self.toggle_inventory();
        }
    }

    /// Opens what a use requested: a screen, bed, vehicle store or merchant.
    fn present_use(&mut self, used: voxelcraft::session::interact::Used) {
        use voxelcraft::session::interact::Used;
        match used {
            Used::OpenVehicle(id) => self.open_vehicle(id),
            Used::OpenMerchant(id) => self.open_merchant(id),
            Used::Screen { cell, block } => self.open_block_screen(cell, block),
            Used::Bed { cell } => self.use_bed(cell),
            // v1.1 Track 5: `sendChestLockedNotifications`' overlay message.
            Used::Locked { cell } => {
                let name = hud::locked_name(&self.world, cell);
                self.show_popup(&format!("{name} is locked!"));
            }
            Used::EditSign { cell, front } => {
                self.open_sign_editor(cell, front);
            }
            Used::Lectern { cell } => self.open_lectern(cell),
            Used::EditCommandBlock { cell } => self.open_command_target(command_block_edit::Edited::Block(cell)),
            Used::EditStructureBlock { cell } => self.open_structure_block(cell),
            Used::Placed(voxelcraft::session::placement::Outcome::Placed { cell, block, .. })
                if block.is_structure_block() =>
            {
                self.world.structure_author(cell, &self.lan.profile);
            }
            Used::EditJigsaw { cell } => self.open_jigsaw(cell),
            Used::EditCommandCart(id) => self.open_command_target(command_block_edit::Edited::Cart(id)),
            Used::OpenBook { slot } => {
                self.open_held_book(slot);
            }
            // `LecternBlock.placeBook`: `BOOK_PUT`, `BLOCKS`, 1, 1 (R16).
            Used::LecternBook { cell } => {
                self.resolve_book_use(None, used);
                let at = cell.as_dvec3() + DVec3::splat(0.5);
                self.audio.play_event(voxelcraft::event_cues::Cue::BookPut, Some(at), None);
            }
            Used::Utility { cell, effect } => self.present_utility(cell, effect),
            _ => {}
        }
    }

    /// Opens the desktop screen for a used workstation or container block.
    fn open_block_screen(&mut self, cell: glam::IVec3, block: Block) {
        match block {
            Block::CRAFTING_TABLE => self.open_crafting_table(cell),
            b if crate::world::furnace::is_furnace(b) => self.open_furnace(cell),
            b if crate::world::chest::is_chest(b) => self.open_chest(cell),
            b if b.is_brewing_stand() => self.open_brewing(cell),
            Block::ENCHANTING_TABLE => self.open_enchanting(cell),
            b if b.is_anvil() => self.open_anvil(cell),
            b if b.base() == Block::GRINDSTONE => self.open_grindstone(cell),
            Block::SMITHING_TABLE => self.open_smithing(cell),
            b if b.base() == Block::STONECUTTER => self.open_workstation(Container::Stonecutter(cell)),
            b if b.base() == Block::LOOM => self.open_workstation(Container::Loom(cell)),
            b if b.base() == Block::CARTOGRAPHY_TABLE => self.open_workstation(Container::Cartography(cell)),
            crate::world::beacon::BEACON => self.open_beacon(cell),
            _ => {}
        }
    }

    fn pick_block(&mut self) {
        if self.lan.client.is_some() {
            // The client's selected slot is authoritative in every input update,
            // so apply a hotbar pick here; the host still performs swaps and
            // Creative stacks for "pick".
            if let Some(i) = self.session.pick_hotbar_slot(&self.world) {
                self.select(i);
            }
            self.lan_command("pick");
            return;
        }
        use voxelcraft::session::interact::Pick;
        match self.session.pick_block(self.body.actions.selected, &self.world) {
            Some(Pick::Select(i)) => self.select(i),
            Some(Pick::Replaced) => self.body.actions.reset(),
            None => {}
        }
    }

    /// Applies `--place` edits (once).
    fn apply_placements(&mut self) {
        let mut failed_placements = 0;
        self.world.with_deferred_meshing(|world| {
            for &(mut pos, block) in &self.place {
                if pos.y == i32::MIN {
                    pos.y = world.generator.column(pos.x, pos.z).height + 1;
                }
                // Fire in an obsidian frame lights it, as `BaseFireBlock.onPlace`
                // does in Java (v1.0 gap Track 5c: how captures build a portal).
                if block == Block::FIRE && world.light_portal(pos) {
                    continue;
                }
                // R15d: a lectern placed `has_book` gets a book and quill, put
                // there as a player does (`LecternBlock.tryPlaceBook`).
                let lectern_book = voxelcraft::world::workstations::lectern(block.0).filter(|l| l.1);
                let block = match lectern_book {
                    Some((facing, _, powered)) => {
                        voxelcraft::world::workstations::lectern_state(facing, false, powered)
                    }
                    None => block,
                };
                // A double plant's lower half brings its upper half, as item placement does.
                world.before_overworld_place(pos, block);
                if !world.set_block(pos, block) {
                    failed_placements += 1;
                    log::warn!("--place {pos} {}: chunk not loaded", block.name());
                } else if lectern_book.is_some() {
                    let book = crate::inventory::Stack::new(crate::item::Item::WRITABLE_BOOK, 1);
                    world.place_lectern_book(pos, book);
                }
            }
        });
        self.world.tick_redstone();
        // v1.0 second gap round R5: `--pot`'s sides, on the pot placed there.
        for (pos, sides) in std::mem::take(&mut self.pots) {
            let d = voxelcraft::inventory::components::PotDecorations {
                sides: sides.map(|s| s.map(|i| crate::inventory::Stack::new(i, 1))),
            };
            let item = voxelcraft::world::utilities::pots::pot_item(d);
            self.world.restore_pot_item(pos, &item);
            // v1.4 Track 4: the same pot as an item, for its slot and hand.
            self.session.inventory.add_stack(item);
        }
        for (pos, lines) in std::mem::take(&mut self.signs) {
            if let Err(e) = self.world.set_sign_text(pos, true, lines) {
                log::warn!("--sign {pos}: {e}");
            }
        }
        for (kind, pos, lit) in std::mem::take(&mut self.carts) {
            // A cushion sits on the floor of its cell.
            if let Some(colour) = kind.cushion() {
                let at = pos.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
                if !crate::world::colour_blocks::cushion::can_be_placed_at(&self.world, at)
                    || self.mobs.entities.place_cushion(colour, at, 0.0).is_none()
                {
                    log::warn!("--cart {pos}: nothing holds a cushion here");
                }
                continue;
            }
            match self.mobs.entities.place_cart(&self.world, kind, pos) {
                // One coal's fuel, with no push, so the lit cart stays put.
                Some(id) if lit => {
                    if let Some(cart) = self.mobs.entities.cart_mut(id) {
                        cart.fuel = crate::entity::minecart::FUEL_PER_ITEM;
                    }
                }
                Some(_) => {}
                None => log::warn!("--cart {pos}: no rail"),
            }
        }
        for (pos, face, item, held) in std::mem::take(&mut self.decor_scene) {
            self.place_scripted_decor(pos, face, item, held);
        }
        for (trident, cell, fire) in std::mem::take(&mut self.projectile_scene) {
            self.mobs.entities.stick_scripted_projectile(trident, cell, fire);
        }
        for (pos, face, strokes) in std::mem::take(&mut self.brush_scene) {
            if !self.world.brush_scripted(pos, face, strokes) {
                log::warn!("--brush {pos}: not a suspicious block");
            }
        }
        // v0.18 Track 6: pinned captures draw their throws and spawn rolls
        // from a fixed point of the entity random sequence.
        if self.mobs.still_mobs() {
            self.mobs.entities.reseed_for_capture(self.world.generator.seed);
        }
        // Fanned out so each one can be seen.
        let drops = std::mem::take(&mut self.drop);
        for (i, &(item, count)) in drops.iter().enumerate() {
            let turn = (i as f64 - (drops.len() as f64 - 1.0) / 2.0) * 0.22;
            let dir = glam::DQuat::from_rotation_y(turn) * self.session.player.forward().as_dvec3();
            self.mobs.entities.throw(Stack::new(item, count), self.session.player.eye(), dir);
        }
        let ahead =
            self.session.player.pos + self.session.player.forward().as_dvec3().with_y(0.0).normalize_or_zero() * 4.0;
        for points in std::mem::take(&mut self.orbs) {
            self.mobs.entities.spawn_xp(ahead + DVec3::Y, points);
        }
        self.placed = true;
        // Preserve the order of existing vehicle and controller scenes.
        // A scripted command can itself place the block we need to open.
        if self.scripted_commands.is_empty() {
            self.open_scripted_block();
        }
        self.spawn_pending_mobs();
        if let Some(name) = self.scripted_ride.take() {
            self.mobs.entities.ensure_mob_ids();
            let mut vehicle = None;
            if let Some(mob) = self.mobs.entities.mobs.iter_mut().find(|m| m.kind.name() == name && m.mount.is_some()) {
                let s = mob.mount.as_mut().unwrap();
                s.tame = true;
                s.slots[0] = Some(Stack::new(Item::SADDLE, 1));
                s.rider = Some(crate::entity::PlayerId::HOST);
                vehicle = Some(crate::entity::mounts::MOB_VEHICLE | mob.uid);
            } else if let Some(cart) = self.mobs.entities.minecarts.iter_mut().find(|c| c.kind.item().name() == name) {
                cart.rider = Some(crate::entity::PlayerId::HOST);
                vehicle = Some(cart.id);
            }
            if let Some(id) = vehicle {
                self.session.player.vehicle = Some(id);
                seat_rider(&self.world, &self.mobs.entities, &mut self.session.player, crate::entity::PlayerId::HOST);
                if self.inventory_open {
                    self.body.container = Container::Minecart(id);
                }
            } else {
                log::warn!("--ride: no scripted vehicle named {name}");
            }
        }
        // Seated once the ground it stands on is in place.
        if let Some(screen) = self.virtual_pad.take() {
            self.virtual_pad(&screen);
        }
        if !self.scripted_commands.is_empty() {
            for line in std::mem::take(&mut self.scripted_commands) {
                self.submit_line(line);
            }
            self.open_scripted_block();
        }
        // Scripted readers need the same source as a real use, after
        // /give, the scene's entities and the scoreboard are available.
        if std::mem::take(&mut self.open_book) && !self.open_held_book(self.body.actions.selected) {
            log::warn!("--open-book: no book in hand");
        }
        log::info!("scripted scene ready: {} placements, {failed_placements} failures", self.place.len());
    }

    fn open_scripted_block(&mut self) {
        if let Some(p) = self.open_block.take() {
            match self.world.get_block(p) {
                Some(Block::CRAFTING_TABLE) => self.open_crafting_table(p),
                Some(b) if crate::world::furnace::is_furnace(b) => self.open_furnace(p),
                Some(b) if crate::world::chest::is_chest(b) => {
                    self.session.unpack_loot(&mut self.world, p, self.body.actions.selected);
                    self.open_chest(p);
                }
                Some(b) if b.is_brewing_stand() => self.open_brewing(p),
                Some(Block::ENCHANTING_TABLE) => self.open_enchanting(p),
                Some(b) if b.is_anvil() => self.open_anvil(p),
                Some(b) if b.base() == Block::GRINDSTONE => self.open_grindstone(p),
                Some(Block::SMITHING_TABLE) => self.open_smithing(p),
                Some(b) if b.base() == Block::STONECUTTER => self.open_workstation(Container::Stonecutter(p)),
                Some(b) if b.base() == Block::LOOM => self.open_workstation(Container::Loom(p)),
                Some(b) if b.base() == Block::CARTOGRAPHY_TABLE => self.open_workstation(Container::Cartography(p)),
                Some(crate::world::beacon::BEACON) => self.open_beacon(p),
                Some(b) if voxelcraft::world::workstations::lectern(b.0).is_some_and(|(_, book, _)| book) => {
                    self.open_lectern(p);
                }
                // v1.14 Track 4: a bed is slept in, by a player beside it.
                Some(b) if b.is_bed() || bed::is_straw(Some(b)) => self.use_bed(p),
                // v1.0 R17c: a sign opens its front's editor.
                Some(_) if self.world.sign_at(p).is_some() => {
                    self.open_sign_editor(p, true);
                }
                // v1.5 Track 4: a command block opens its edit screen.
                Some(b) if b.is_jigsaw() => self.open_jigsaw(p),
                Some(b) if voxelcraft::world::command_block::owns(b.0) => {
                    self.open_command_target(command_block_edit::Edited::Block(p));
                }
                Some(b) if b.is_structure_block() => self.open_structure_block(p),
                _ => log::warn!("--open-block {p}: no container there"),
            }
        }
    }

    /// Drives `--screenshot`: once streaming settles, capture a frame and
    /// report completion on the frame after.
    fn screenshot_done(&mut self) -> bool {
        let Some(path) = self.screenshot.clone() else { return false };
        // R8c: `--gateway-age` holds the gateways' age from the settled world
        // until the capture: a spawn beam lasts 200 ticks, fewer than a
        // software renderer's frames can take, so a one-off setting had
        // passed before the frame was drawn (R8b's missing capture).
        if self.screenshot_state >= 1
            && let Some(age) = self.gateway_age
            && let Some(fight) = &mut self.mobs.entities.fight
        {
            for g in &mut fight.gateway_entities.list {
                (g.age, g.cooldown) = (age, 0);
            }
        }
        let settled = self.world.loaded_chunks() > 0 && self.world.pending_jobs() == 0;
        if self.open_trading
            && self.placed
            && self.mobs.waited()
            && let Some(id) = self.mobs.entities.target_merchant(
                &self.world,
                self.session.player.eye(),
                self.session.player.forward().as_dvec3(),
                self.session.entity_reach(),
            )
            && self
                .mobs
                .entities
                .merchant(id)
                .and_then(|m| m.villager.as_ref())
                .is_some_and(|v| v.offers.iter().any(Option::is_some))
        {
            if !self.open_pad_trading(id) {
                self.open_merchant(id);
            }
            self.open_trading = false;
        }
        match self.screenshot_state {
            0 if settled && !self.placed => {
                self.apply_placements();
                false
            }
            // Paused captures cannot drain simulation work queued by
            // --place (fluid wakeups, falling blocks). Wait only for jobs.
            0 if settled
                && (self.menu.is_open()
                    || self.console.open
                    || self.world.is_idle()
                    || self.screenshot_settled.get_or_insert_with(Instant::now).elapsed() >= SCREENSHOT_FLUID_WAIT)
                && self.mobs.waited() =>
            {
                if let Some(age) = self.gateway_age {
                    log::info!(
                        "--gateway-age {age}: {}",
                        self.mobs.entities.fight.as_ref().map_or("no End fight here".to_string(), |f| format!(
                            "{} gateways known",
                            f.gateway_entities.list.len()
                        ))
                    );
                }
                if let Some(age) = self.gateway_age
                    && let Some(fight) = &mut self.mobs.entities.fight
                {
                    // Gateways within 24 blocks join the fight's list if
                    // they aren't in it, so a fresh capture world shows them.
                    let at = self.session.player.pos.floor().as_ivec3();
                    for dy in -24..=24 {
                        for dz in -24..=24 {
                            for dx in -24..=24 {
                                let p = at + IVec3::new(dx, dy, dz);
                                if self.world.get_block(p) == Some(Block::END_GATEWAY) {
                                    fight.gateway_entities.placed(p);
                                }
                            }
                        }
                    }
                    for g in &mut fight.gateway_entities.list {
                        (g.age, g.cooldown) = (age, 0);
                    }
                    log::info!("--gateway-age {age}: {} gateways after the scan", fight.gateway_entities.list.len());
                }
                // `--turn`: the frame before the capture looks back by about
                // one frame's turn, and the capture turns into the pose.
                if let Some((rate, from)) = &mut self.turn {
                    let yaw = self.session.player.yaw;
                    *from = Some(yaw);
                    self.session.player.yaw = yaw - (*rate * self.last_frame.elapsed().as_secs_f32()).to_radians();
                }
                self.press_scripted_keys();
                self.screenshot_state = 1;
                false
            }
            // v0.18 Track 7: `--panorama`: the six faces first, one per frame.
            // Each face is drawn and captured on the frame after it is set.
            1 if let Some(dir) = self.panorama_out.clone() => {
                if self.panorama_face.is_some() && !self.renderer.capture_saved() {
                    return false;
                }
                let face = self.panorama_face.map_or(0, |f| f + 1);
                if face < 6 {
                    if let Err(e) = std::fs::create_dir_all(&dir) {
                        self.renderer.fail_capture(format!("--panorama: can't create {}: {e}", dir.display()));
                        return false;
                    }
                    self.panorama_face = Some(face);
                    self.renderer.request_capture(dir.join(format!("panorama_{face}.png")));
                } else {
                    if let Err(reason) = finish_panorama(&dir) {
                        self.renderer.fail_capture(reason);
                        return false;
                    }
                    self.panorama_face = None;
                    self.panorama_out = None;
                }
                false
            }
            // v1.0 gap track 6: `--item-review`: one item a frame, then the
            // screenshot.
            1 if self.item_review.is_some() => {
                if let Err(reason) = self.step_item_review() {
                    self.renderer.fail_capture(reason);
                }
                false
            }
            // `--world-icon` waits for the icon before the screenshot.
            1 if self.world_icon.as_ref().is_some_and(|i| !i.done()) && self.screenshot.is_some() => false,
            // Settled for one frame (uploads applied); capture on the next.
            1 => {
                if let Some((_, Some(yaw))) = self.turn {
                    self.session.player.yaw = yaw;
                }
                self.renderer.request_capture(path);
                self.screenshot_state = 2;
                false
            }
            2 => self.renderer.capture_saved(),
            _ => false,
        }
    }

    /// Drives `--bench-render`: after streaming settles, spins the camera a
    /// full turn, waiting for the GPU every frame, then prints timings.
    fn bench_render_done(&mut self) -> bool {
        const FRAMES: usize = 360;
        let settled = self.world.loaded_chunks() > 0 && self.world.pending_jobs() == 0;
        let Some(times) = self.bench_render.as_mut() else { return false };
        if times.is_empty() && !settled {
            self.frame_started = None;
            return false;
        }
        self.renderer.wait_idle();
        if let Some(start) = self.frame_started.take() {
            times.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        if times.len() >= FRAMES {
            let mut sorted = std::mem::take(times);
            self.bench_render = None;
            sorted.sort_by(f64::total_cmp);
            let avg = sorted.iter().sum::<f64>() / sorted.len() as f64;
            let s = self.renderer.stats;
            println!(
                "render {}x{} rd={}: avg {:.2} ms ({:.0} fps), p50 {:.2} ms, p99 {:.2} ms, max {:.2} ms",
                self.renderer.size().0,
                self.renderer.size().1,
                self.world.render_distance(),
                avg,
                1000.0 / avg,
                sorted[sorted.len() / 2],
                sorted[sorted.len() * 99 / 100],
                sorted[sorted.len() - 1],
            );
            println!(
                "last frame: {} meshes, {} visible, {} draw calls, {:.2}M quads, {:.0} MB quad data ({:.0} MB reserved)",
                s.meshes,
                s.visible,
                s.draw_calls,
                s.quads as f64 / 1e6,
                s.gpu_used_bytes as f64 / 1e6,
                s.gpu_bytes as f64 / 1e6
            );
            return true;
        }
        self.session.player.yaw += std::f32::consts::TAU / FRAMES as f32;
        self.frame_started = Some(Instant::now());
        false
    }

    /// Sample held keys and a queued jump tap for a gameplay tick; return neutral input while control is blocked.
    fn movement_input(&self, arriving: bool) -> MoveInput {
        use keys::Action as A;
        let held = |a: A| self.held(a);
        let axis = |pos: A, neg: A| held(pos) as i32 as f64 - held(neg) as i32 as f64;
        if !self.menu.is_open()
            && !self.console.open
            && self.mouse_grabbed
            && !self.inventory_open
            && !self.session.vitals.is_dead()
            && self.session.sleeping.is_none()
            && !arriving
        {
            MoveInput {
                forward: axis(A::Forward, A::Back),
                right: axis(A::Right, A::Left),
                jump: held(A::Jump) || self.jump_pressed,
                descend: held(A::Sneak),
                sprint: held(A::Sprint),
                using_item: self.body.actions.eat_timer > 0.0 || self.session.using_item(),
                // Too hungry to sprint at 6 food or less (survival), or blind.
                sprint_blocked: !self.session.vitals.may_sprint(self.session.mode.invulnerable()),
            }
        } else {
            MoveInput::default()
        }
    }

    /// Attack/mine button (left click, or a controller's RT) pressed or released.
    fn attack_button(&mut self, pressed: bool) {
        let spectates = pressed && self.spectator_attack(None).is_some();
        if self.lan.client.is_some() {
            self.body.left_held = pressed;
            self.lan_button_edge(true, pressed);
            if pressed && !spectates {
                self.hand.swing();
            }
            return;
        }
        if spectates {
            return;
        }
        let sprint = self.sprinting_for_attack();
        let hit_player = pressed
            && self.session.mode.can_interact()
            && self.attack_lan_player(&lan::PlayerRef::Host, self.body.actions.selected, sprint);
        self.with_hands(|hands| hands.attack_button(pressed, hit_player));
    }

    /// The swap-hands key: the selected stack and the off-hand trade places.
    fn swap_hands(&mut self) {
        self.with_hands(|hands| hands.swap_hands());
    }

    /// v1.0 Track 9: Attack or Use in Toggle mode (`toggleAttack`,
    /// `toggleUse`). Java's `ToggleKeyMapping` flips the held state on each
    /// press, and every press is still a click (`KeyMapping.click`), which
    /// `Minecraft.handleKeybinds` acts on before reading the held state.
    fn toggled_press(&mut self, attack: bool) {
        let action = if attack { ToggleAction::Attack } else { ToggleAction::Use };
        let down = if attack { self.body.left_held } else { self.body.right_held };
        for (pressed, button_attack) in toggled_presses(action, down, self.session.using_item()) {
            if button_attack {
                self.attack_button(pressed);
            } else {
                self.use_button(pressed);
            }
        }
    }

    /// Use button (right click, or a controller's LT) pressed or released.
    fn use_button(&mut self, pressed: bool) {
        if self.lan.client.is_some() {
            self.body.right_held = pressed;
            self.lan_button_edge(false, pressed);
            // v1.14 Track 7: an item that is held up is used without a
            // swing; the host's state shows it in use a moment later.
            let (slot, sneaking) = (self.body.actions.selected, self.sneak_building());
            if pressed && !self.session.held_up_by_use(slot, &self.world, sneaking) {
                self.hand.swing();
            }
            return;
        }
        if pressed && self.spectator_use(None) {
            return;
        }
        self.with_hands(|hands| hands.use_button(pressed));
    }

    /// Held attack/use buttons for one tick: mining, repeated breaking or
    /// placing, eating and drawing a bow.
    fn act(&mut self, acting: bool, dt: f64) {
        // Agents (controller/LAN hands) charge in their own tick; this is the host's.
        self.session.tick_attack_strength(self.body.actions.selected);
        // v1.0 second gap round R3: `onEquipItem`'s equip sounds.
        self.session.equip_sounds(&mut self.mobs.entities);
        if let Some(shot) = self.session.tick_weapons(&mut self.mobs.entities) {
            items::shot_sound(&mut self.audio, shot.ranged);
        }
        let aiming = self.attacking();
        self.with_hands(|hands| {
            hands.finish_teleport();
            hands.act(acting, dt, aiming);
        });
    }

    /// v1.0 R2: the host's `ServerPlayerGameMode.tick`, every tick after
    /// its hands act (agents run theirs in their own tick).
    fn tick_server_destroy(&mut self) {
        self.with_hands(|hands| hands.server_destroy());
    }

    /// Covers are computed before borrowing the viewer mutably, using
    /// only people currently standing in this level.
    fn interaction_cover(
        &self,
        viewer: &voxelcraft::session::PlayerSession,
    ) -> Option<voxelcraft::spectating::PlayerCover> {
        let host = (self.host_here() && self.credits.is_none()).then_some(&self.session);
        let others = self.agents.players.values().filter(|b| b.active).map(|b| &b.agent.session);
        self.mobs.entities.interaction_cover(viewer, host.into_iter().chain(others))
    }

    /// Runs `f` on the acting player's hands and resolves what it requests.
    fn with_hands<R>(&mut self, f: impl FnOnce(&mut hands::Actor) -> R) -> R {
        let sneaking = self.sneak_building();
        let sprinting = self.sprinting_for_attack();
        let others = self.agents.positions();
        let cover = self.interaction_cover(&self.session);
        let (result, requests) = self.mobs.entities.with_interaction_cover(cover, |entities| {
            let mut actor = hands::Actor {
                session: &mut self.session,
                body: &mut self.body,
                hand: &mut self.hand,
                world: &mut self.world,
                entities,
                audio: &mut self.audio,
                gamerules: &self.gamerules,
                sneaking,
                sprinting,
                others: &others,
                requests: Vec::new(),
                protected_spawn: None,
            };
            let result = f(&mut actor);
            (result, actor.requests)
        });
        if self.session.has_sign_click() {
            self.run_sign_click(None, false);
        }
        for request in requests {
            match request {
                // The host's sprint follows the held key, which Java's client also re-engages.
                hands::Request::StopSprint => {}
                hands::Request::Smash(smash) => self.smash_players(crate::entity::PlayerId::HOST, &smash),
                hands::Request::Stab(reach) => self.stab_players(crate::entity::PlayerId::HOST, &reach),
                hands::Request::Charge(reach) => self.charge_players(&lan::PlayerRef::Host, &reach),
                hands::Request::Popup(text) | hands::Request::Overlay(text) => self.show_popup(&text),
                hands::Request::Open(used) => self.present_use(used),
                hands::Request::MagicDamage(amount) => {
                    self.damage_player(amount, voxelcraft::simulation::damage::Cause::MAGIC);
                }
                hands::Request::Sweep { target_box, strength, held } => {
                    self.sweep_lan_players(&lan::PlayerRef::Host, target_box, strength, held);
                }
            }
        }
        result
    }

    /// What the window shows, for how soon it needs its next frame.
    fn scene(&self) -> pacing::Scene {
        let shared = self.agents.host.is_some() || self.lan.host.is_some() || self.lan.client.is_some();
        // Scripted runs (captures, benchmarks) draw as fast as they can.
        if self.settings_path.is_none() || !pauses_simulation(self.menu.pauses(), shared) {
            return pacing::Scene::Live;
        }
        pacing::Scene::Paused { busy: self.pads.connected() || self.menu_moves || self.world.pending_jobs() > 0 }
    }

    /// Poll streaming, run due fixed gameplay ticks and render interpolated positions.
    /// Offline pause keeps streaming active and snaps interpolation to the current state.
    fn frame(&mut self) {
        self.benchmark_frame();
        self.menu_moves = pacing::take_moving();
        let now = Instant::now();
        self.poll_lan();
        self.poll_agents();
        self.poll_mods();
        // v1.0 final F6: Chat Delay's held lines (`ChatListener.tick`).
        self.console.release(self.settings.chat.delay);
        // v1.0 final track F1: the drag's preview for this frame's slots.
        self.screen_mouse.preview = if self.inventory_open { self.drag_preview() } else { None };
        // v1.0 gap Track 8d: only a pause screen pauses (`isPauseScreen`):
        // not the sign editor, a lectern's book or the console (Java's
        // `ChatScreen`). Track 8e: nor the End credits (`WinScreen` with
        // its poem), during which the player has left the level.
        let paused = pauses_simulation(
            self.menu.pauses(),
            self.agents.host.is_some() || self.lan.host.is_some() || self.lan.client.is_some(),
        );
        // R18: the pause screen pauses the sound instances.
        self.audio.pause_instances(paused);
        self.respawn_if_due();
        self.sync_death_screen();
        self.yield_console();
        self.update_bed_screen();
        self.track_bundle_hover();
        let elapsed = now - self.last_frame;
        self.last_frame = now;
        let before = self.clock.paused();
        // v1.7 Track 5: `/tick rate` sets how long a tick is (a LAN guest
        // follows its host's).
        if self.clock.tick_length() != self.tick_rate.tick_duration() {
            self.clock.set_tick_length(self.tick_rate.tick_duration());
        }
        let ticks = self.clock.advance(elapsed, paused);
        // v1.8 Track 4: resource packs' animated textures tick with the
        // client, so `/tick freeze` holds them and `/tick rate` slows them.
        self.renderer.set_texture_tick(texture_tick(&self.tick_rate));
        // v1.7 Track 5: a sprint runs its ticks back to back in place of
        // the clock's (`MinecraftServer.runServer` skips the wait).
        let sprinting = !paused && self.lan.client.is_none() && self.tick_rate.sprinting();
        let ticks = if sprinting { 0 } else { ticks };
        // `IntegratedServer.tickPaused` counts the open world's time.
        let ticks_in = |d: std::time::Duration| (d.as_millis() / 50) as u32;
        let idle = ticks_in(self.clock.paused()) - ticks_in(before);
        if idle > 0 {
            self.session.stats.add(voxelcraft::session::stats::Custom::TotalWorldTime, idle);
            self.idle_mods();
        }
        let dt = if paused { 0.0 } else { elapsed.as_secs_f64().min(0.25) };
        self.update_credits(elapsed.as_secs_f32().min(0.25));
        self.menu_tick();
        self.pad_screens_frame();
        if let Some(action) = self.death_tick() {
            self.menu_action = Some(action);
        }
        self.recipe_book_frame();
        self.anvil_frame();
        self.screenshots_frame();
        self.debug_frame();
        self.spectator_frame();
        self.smooth_camera_frame(elapsed.as_secs_f64());
        self.screen_focus_frame();
        // Benchmark scenes take no controller input (a stray Start would pause sampling).
        if self.lan.client.is_none() && self.benchmark.is_none() {
            self.poll_pads(dt as f32, paused);
        }

        // Streaming and GPU uploads continue during offline pause.
        if self.lan.client.is_none() {
            let eye = self.session.player.eye();
            self.update_arrival();
            // Moved by the arrival (a portal, a respawn, or towards a target
            // still loading): the camera snaps, as for any teleport.
            if self.session.player.eye() != eye {
                self.previous_eye = self.session.player.eye();
            }
        }
        let viewers: Vec<DVec3> = self.followed().map(|(_, b)| b.agent.session.player.pos).collect();
        self.world.set_viewers(&viewers);
        // Streaming spends at most this much of a frame on light; the rest
        // is resolved before the frame's first tick, below.
        self.world.set_stream_light_budget(Some(STREAM_LIGHT_BUDGET));
        // v1.2 Track 9: Biome Blend (a no-op unless it changed, or this is
        // a new world or dimension).
        self.world.set_biome_blend(self.settings.biome_blend);
        // Round 2 of Enhanced graphics: fluids' flow for Water Detail, and
        // Classic's quads without it.
        self.world.set_fluid_detail(
            self.settings.enhanced_graphics
                && self.renderer.effects_supported
                && self.settings.effects.water != crate::render::Quality::Off,
        );
        // v1.7 Track 4: and when the packs' colour maps changed.
        self.world.sync_pack_tints();
        // v1.10 Track 6 (PLY-03d): spectators under
        // `spectators_generate_chunks` false load no chunks (a LAN guest's
        // replica has its own rules, so only the host's world reads it).
        let host_loads = self.lan.client.is_some() || self.gamerules.generates_chunks(self.session.mode);
        self.world.set_spectator_view(!host_loads);
        let agents = self.agents.chunk_loading_positions(&self.gamerules);
        self.world.update_players(self.session.player.pos, &agents);
        if self.lan.client.is_none()
            && !self.placed
            && self.screenshot.is_none()
            && self.world.pending_jobs() == 0
            && self.world.loaded_chunks() > 0
        {
            self.apply_placements();
        }
        benchmark::mark(&mut self.benchmark, 0);
        if ticks > 0 {
            // Ticks read light exactly as when streaming resolved all of it
            // each frame. v1.0 Track 2: light settling only beyond the
            // simulated area is left to the streaming budget, as nothing the
            // tick reads can see it; a LAN host still resolves all of it
            // for the chunks it sends.
            if self.lan.host.is_some() {
                self.world.update_block_light();
            } else {
                self.world.settle_light_for_ticks();
            }
        }
        for _ in 0..ticks {
            self.client_ticks += 1;
            self.titles.tick();
            self.locator_client_tick();
            self.tick_client_mods();
            if self.lan.client.is_some() {
                self.tick_lan_client();
            } else {
                let started = Instant::now();
                self.tick();
                self.respawn_if_due();
                let took = started.elapsed().as_secs_f64();
                self.lan.stats_tick_secs += took;
                self.lan.stats_tick_max = self.lan.stats_tick_max.max(took);
                // v1.7 Track 5: `/tick query`'s tick times.
                self.tick_rate.record(started.elapsed().as_nanos() as u64, false);
                self.send_lan_state();
            }
            self.tick_views();
        }
        if sprinting {
            self.sprint_ticks();
        }
        self.sprint_reports();
        if ticks > 0 {
            benchmark::mark(&mut self.benchmark, 1);
        }
        if paused {
            self.previous_eye = self.session.player.eye();
            self.mobs.entities.snapshot_positions();
            self.world.snapshot_falling_positions();
        }
        let dragon_music =
            self.mobs.entities.fight.as_ref().is_some_and(|f| f.boss_bar(self.session.player.pos).is_some());
        self.audio.update_music(
            &self.session.player,
            &self.world,
            self.session.mode == GameMode::Creative,
            dragon_music,
            self.credits.is_some(),
        );
        let alpha = if paused { 1.0 } else { self.clock.alpha() };
        self.update_audio(dt, alpha, paused);
        self.mobs.entities.frozen = !self.tick_rate.runs_normally();
        let eye = self.view_eye(alpha);
        self.rendered_eye = eye;
        // v1.0 Track 9: `Camera.alignWithEntity`: the eased eye height and
        // the rider's camera distance.
        let eye = eye + glam::DVec3::Y * self.session.player.camera_eye_offset(alpha as f32);
        let distance =
            self.mobs.entities.camera_distance(self.session.player.vehicle, self.session.third_person_distance());
        let (camera, forward) =
            match voxelcraft::camera::sleeping_view(&self.session.player, self.camera.first_person()) {
                // v1.0 round 2 R1: `Camera.setup` for a sleeper in first person.
                Some((lift, forward)) => (eye + lift, forward),
                None => self.camera.view_at(&self.world, eye, self.view_look(&self.session, alpha as f32), distance),
            };
        self.show_scripted();
        // v1.0 second gap round R5: the off-hand's stack and draw; v1.14
        // Track 7: whatever either hand uses.
        self.hand.follow(&self.session, self.body.actions.selected);
        self.hand.fishing = self.mobs.entities.has_bobber(self.own_id());
        self.hand.update(
            dt as f32,
            self.held_item(),
            // The item review shows each one raised, however slow it is.
            if self.item_review.is_some() {
                1.0
            } else {
                self.session.item_swap_scale(self.body.actions.selected, 1.0)
            },
            self.session.player.hands_busy,
        );
        // v1.8 Track 3: what a pack's item model properties read this frame.
        self.feed_item_scene();
        self.animate_hands(dt as f32, alpha, paused);
        self.saving.advance(dt as f32);
        for (pos, mesh) in self.world.drain_mesh_updates() {
            match mesh {
                Some(mesh) => self.renderer.upload_mesh(pos, mesh),
                None => self.renderer.remove_mesh(pos),
            }
        }
        // Scripted runs (screenshots, benchmarks) have no options path and never autosave.
        if self.settings_path.is_some() && now - self.last_save > AUTOSAVE_EVERY {
            // A death the save's settling caused respawns at the next
            // frame's start, before its camera is sampled.
            self.autosave();
        }
        self.poll_region_storage();

        // --- Render ---------------------------------------------------------
        // Weather, the two sky timelines and the skybox are independent.
        let mut sky = sky_state(self.day_time);
        let celestials = self.dimension.visuals().inline.then(|| {
            voxelcraft::atmosphere::celestials(
                self.dimension,
                (self.day_time.rem_euclid(1.0) * voxelcraft::atmosphere::DAY_TICKS) as u32,
                self.day_count,
                voxelcraft::atmosphere::Weather {
                    rain: self.weather.rain_level(),
                    thunder: self.weather.thunder_level(),
                },
            )
        });
        if let Some(c) = celestials {
            sky.sun_dir = glam::Vec3::from_array(c.sun);
        }
        let scene = split::Scene {
            sky,
            celestials,
            rain: if self.dimension.can_have_weather() { self.weather.strength } else { 0.0 },
            time: self.animation_time.unwrap_or_else(|| (now - self.started).as_secs_f32()),
            alpha,
            now,
            ticks: (dt * 20.0) as f32,
        };
        let atmosphere =
            self.atmosphere(&scene, 0, camera, forward, &self.session.vitals, self.session.mode == GameMode::Spectator);
        let fog_end = atmosphere.end();
        // v1.5 Track 6 (DEF-04): every player's skin layer for this frame.
        self.update_skins();
        let through = self.hide_seen_through();
        let dial = self.dial_of(&self.session.player);
        let others: Vec<(&Player, DVec3, crate::entity::model::PlayerAppearance, Option<scoreboard::NameTag>)> = self
            .agents
            .players
            .iter()
            .filter(|(_, b)| b.active && b.agent.session.vitals.visible())
            .filter(|(_, b)| spectator::shows_to(&b.agent.session, self.session.mode))
            .map(|(name, b)| {
                let pose =
                    dial.at(b.agent.session.player.yaw, b.agent.session.player.pos.x, b.agent.session.player.pos.z);
                (
                    &b.agent.session.player,
                    b.agent.previous_pos.lerp(b.agent.session.player.pos, alpha),
                    crate::entity::model::PlayerAppearance {
                        // v1.6 Track 5: the outline in the team's colour.
                        outline: Some(self.scoreboard.outline_rgb(name)),
                        ghost: b.agent.session.mode == GameMode::Spectator,
                        ..b.dress(Self::stamp_look(
                            pose,
                            b.hand.appearance(
                                &b.agent.session.vitals,
                                alpha,
                                b.agent.session.inventory.armor,
                                b.agent.session.inventory.get(b.agent.selected),
                                b.agent.session.inventory.offhand,
                            ),
                        ))
                    },
                    // v1.5 Track 2: as the host's team sees theirs.
                    self.name_tag(&self.lan.profile, name),
                )
            })
            .collect();
        benchmark::mark(&mut self.benchmark, 2);
        let draw = atmosphere
            .draw_distance(self.session.player.pos, self.world.render_distance())
            .scaled(self.settings.entity_distance);
        // v1.6 Track 5: mobs' outlines in their teams' colours.
        self.mobs.entities.set_outline_colors(self.scoreboard.entity_outline_colors());
        let pointed = self.pointed_interaction(&self.session, None);
        self.mobs.entities.set_display_view(self.settings.background_opacity(0.25), pointed);
        let players = self.agents.players.values().filter(|b| b.active).map(|b| &b.agent.session);
        self.mobs.entities.set_name_view(&self.world, &self.session, players, self.show_hud);
        let viewports = self.viewports();
        // Use the same projection for pre-pose visibility and the final draw,
        // including panorama faces and camera distortions.
        let (fov, hud_fov) = self.view_fov(&self.view, &self.session.vitals, atmosphere.medium, alpha as f32);
        let (forward, view_effect, fov_y) = if let Some(face) = self.panorama_face {
            let (axis, effect) = panorama_face_view(face);
            (axis, effect, std::f32::consts::FRAC_PI_2)
        } else {
            let effect = voxelcraft::camera::view_effect(
                &self.session.player,
                &self.session.vitals,
                alpha as f32,
                self.settings.view_bobbing,
                self.settings.damage_tilt,
            ) * self.view.distortion.warp(alpha as f32, self.settings.distortion);
            (forward, effect, fov.to_radians())
        };
        self.view.eye.set(self.panorama_face.is_none().then_some(screen_effects::Eye {
            camera,
            forward,
            fov,
            hud_fov,
            time: scene.time,
            alpha: alpha as f32,
        }));
        let caster_light =
            scene.caster_light(&self.settings, camera, self.renderer.sun_supported && self.dimension.has_sun());
        let visible = crate::render::pose_filter(forward, view_effect, fov_y, viewports[0], caster_light);
        // v1.14 Track 19: what flies takes the light of its place, and a
        // hook hangs from its rod.
        let light = |pos| fishing_lines::light_at(&self.world, pos);
        let sight = crate::entity::model::MobView { forward, visible: Some(&visible), light: Some(&light) };
        let vp = viewports[0];
        let in_hand = self.camera.first_person().then(|| self.in_hand(eye, forward, &vp));
        let lines = self.fishing_lines(self.own_id(), in_hand.as_ref(), (camera, &draw), alpha);
        let ropers = self.ropers(&lan::PlayerRef::Host, self.camera.first_person(), alpha);
        let frozen = self.frozen_alpha(alpha);
        self.mobs.entities.settle(&self.world, camera, &ropers, alpha);
        self.mobs.entities.mesh(&self.world.maps, camera, sight, draw, scene.time, alpha);
        // `Minecraft.shouldEntityAppearGlowing`: Highlight Players.
        let outlined = self.session.mode == GameMode::Spectator && self.held(keys::Action::SpectatorOutlines);
        // v0.18 Track 6: ground shadows, for the players drawn in this view too.
        let bodies = others.iter().filter(|o| !o.2.ghost).map(|o| o.1);
        let mut casters = shadow_casters(&self.world, bodies, alpha, through);
        if !self.camera.first_person() && casts_shadow(&self.session.vitals, self.session.mode) {
            casters
                .push(voxelcraft::entity::shadow::player(eye - (self.session.player.eye() - self.session.player.pos)));
        }
        let verts = self.mobs.entities.shadows(&self.world, camera, alpha, &casters, self.settings.entity_shadows);
        let lens = Lens { forward, fov_y, height: vp.height as f32, window: self.renderer.size().0 as f32 };
        line::build(&lines, camera, &lens, verts);
        push_avatars(&self.world, &others, (camera, forward), fog_end, scene.time, outlined, verts);
        crate::render::signs::text(
            &mut self.mobs.sign_text,
            crate::render::signs::FONT_VERSION,
            &self.world,
            camera,
            verts,
        );
        let scoping = self.session.view_scoping(self.body.actions.selected);
        crate::entity::model::build_beacon_beams(&self.world, camera, scoping, scene.time, draw, verts);
        crate::entity::model::build_conduits(&self.world, camera, forward, scene.time, draw, verts);
        // R15d (AUT-04c): `LecternRenderer`'s book.
        crate::entity::model::build_lectern_books(&self.world, camera, draw, verts);
        self.mobs.table_books.build(&self.world, camera, draw, frozen, verts);
        crate::entity::model::build_spawner_displays(&self.world, camera, frozen, draw, verts);
        if let Some(age) = self.elder_curse {
            crate::entity::model::build_elder_curse(age as f32 + alpha as f32, forward, verts);
        }
        // `extractVisibleEntities`: not while the view is another entity's.
        if !self.camera.first_person() && self.session.camera.is_none() {
            let glow = verts.glow_start();
            let look = Self::stamp_look(
                dial,
                self.hand.appearance(
                    &self.session.vitals,
                    alpha,
                    self.session.inventory.armor,
                    self.session.inventory.get(self.body.actions.selected),
                    self.session.inventory.offhand,
                ),
            );
            // v1.0 R17b: Skin Customization's outer layers; R17c: Main Hand.
            let look = crate::entity::model::PlayerAppearance {
                view: forward,
                model_parts: self.settings.model_parts,
                left_handed: self.settings.left_handed,
                // R11f: the parrots on the host's shoulders.
                shoulders: self.session.shoulders.variants,
                // v1.5 Track 6 (DEF-04): the chosen skin.
                skin: self.skins.local_ref,
                // v1.6 Track 5: the outline in the team's colour.
                outline: Some(self.scoreboard.outline_rgb(&self.lan.profile)),
                ghost: self.session.mode == GameMode::Spectator,
                glowing: look.glowing || outlined,
                ..look
            };
            crate::entity::model::build_player(
                &self.session.player,
                eye - (self.session.player.eye() - self.session.player.pos),
                camera,
                (
                    crate::entity::sky_light(&self.world, eye),
                    self.world.block_light(eye.floor().as_ivec3()) as f32 / 15.0,
                ),
                scene.time,
                look,
                verts,
            );
            verts.glow_end(glow.in_color(look.outline.unwrap_or(crate::entity::model::WHITE_OUTLINE)), look.glowing);
        }
        self.renderer.set_entities(verts, caster_light);
        benchmark::mark(&mut self.benchmark, 3);
        self.renderer.set_particles(&self.particles.pool, &self.world, camera, alpha, self.session.id);
        weather::sheets(
            &self.world,
            camera,
            scene.rain * f32::from(self.settings.weather_opacity) * 0.01,
            self.settings.weather_radius as i32,
            &mut self.weather_verts,
        );
        self.renderer.set_weather(&self.weather_verts);
        let border = self.border_wall(camera, scene.alpha);
        self.renderer.set_world_border(&border);
        self.draw_debug_shapes(camera, (forward, view_effect), &draw, alpha);
        // v0.18 Track 9: the captions as heard from the camera this frame.
        {
            let forward = self.session.player.forward().as_dvec3();
            let right = forward.cross(glam::DVec3::Y).normalize_or_zero();
            self.captions = self.audio.subtitles(self.session.player.eye(), forward, right);
        }
        // R16: with the HUD hidden (F1) Java still draws an open in-game
        // screen such as the inventory, and the captions over it.
        let (ui, blur_from, portrait) = if self.show_hud
            || self.inventory_open
            || self.session.vitals.is_dead()
            || self.menu.is_open()
            || self.console.open
            || self.credits.is_some()
        {
            self.build_ui(now)
        } else {
            self.toasts_frame(None);
            // v1.14 Track 7: F1 leaves what is right before the eye.
            (self.bare_view_ui(), None, None)
        };
        let mut params = FrameParams {
            mob_counts: [self.mobs.entities.mobs.len(), self.mobs.entities.rendered],
            flat: self.world.generator.is_flat(),
            camera,
            coverage: atmosphere.coverage,
            forward,
            view_effect,
            fov_y,
            sky_color: [0.0; 3],
            fog_color: [0.0; 3],
            fog_start: 0.0,
            fog_end: 0.0,
            fog_render: [0.0; 2],
            sky_end: 0.0,
            cloud_end: 0.0,
            sky_occluder: None,
            improved_fog: self.settings.improved_fog,
            sunrise: [0.0; 4],
            sky_light_color: [1.0; 3],
            clouds: self.cloud_params(&scene, atmosphere.cloud_color),
            cloud_color: [0.0; 4],
            daylight: atmosphere.sky_light.0 + self.end_flash_light(alpha as f32),
            zenith_color: [0.0; 3],
            sun_dir: scene.sky.sun_dir,
            dimension: self.dimension,
            enhanced_graphics: self.settings.enhanced_graphics,
            sun_shadows: self.settings.sun_shadows,
            reflections: self.settings.reflections,
            edge_smoothing: self.settings.edge_smoothing,
            effects: self.settings.effects,
            render_scale: f32::from(self.settings.render_scale) / 100.0,
            look: Default::default(),
            entity_shadows: self.settings.entity_shadows,
            time: scene.time,
            // v1.1 Track 5: `GameRenderer.shouldRenderBlockOutline`: an
            // Adventure player sees the outline only on a block the main
            // hand may break or be used on.
            highlight: self
                .target()
                .filter(|_| self.mob_target().is_none())
                // v1.14 Track 9: a spectator only on one it can look into.
                .filter(|_| self.session.mode != GameMode::Spectator || self.spectator_outline(&self.session, None))
                .filter(|&(p, _)| {
                    let hand = self.session.inventory.get(self.body.actions.selected);
                    self.session.mode != GameMode::Adventure
                        || (hand.is_some()
                            && (self.session.may_break_block_at(&self.world, p, hand)
                                || self.session.may_use_item_on_at(hand, &self.world, p)))
                })
                .map(|(p, _)| crate::render::selection::Outline::new(&self.world, p)),
            cracks: self.cracks_seen_from(eye),
            block_models: {
                let mut models = self.block_models(frozen, camera, &draw, through);
                crate::render::signs::shelf_items(&self.world, camera, &mut models);
                crate::render::campfires::cooking_items(&self.world, camera, &mut models);
                crate::render::brushable::emerging_items(&self.world, camera, crate::render::signs::RANGE, &mut models);
                models
            },
            signs: crate::render::signs::models(&self.world, camera),
            // `ItemInHandRenderer` hides the hands while scoping, and
            // `GameRenderer.renderItemInHand` a spectator's.
            hand: self.view.hands(
                (self.camera.first_person()
                    && self.session.mode != GameMode::Spectator
                    && self.show_hud
                    && !self.session.vitals.is_dead()
                    && self.session.sleeping.is_none()
                    && !self.session.view_scoping(self.body.actions.selected))
                .then(|| {
                    let eye = self.session.player.eye();
                    let held = self.session.inventory.get(self.body.actions.selected);
                    let hand = self.map_hand(
                        &self.session,
                        self.body.actions.selected,
                        Self::stamp_hand(
                            held.map_or(dial, |s| dial.for_stack(&s)),
                            self.hand.view(crate::entity::sky_light(&self.world, eye), self.torch_light(eye)),
                        ),
                    );
                    // v1.0 R17c: Main Hand.
                    // v1.2 Track 7 (GEN-06): Skin Customization's sleeves.
                    let parts = self.settings.model_parts;
                    let hide_sleeves = [
                        !parts.shows(voxelcraft::entity::player_model::ModelParts::RIGHT_SLEEVE),
                        !parts.shows(voxelcraft::entity::player_model::ModelParts::LEFT_SLEEVE),
                    ];
                    // v1.5 Track 6 (DEF-04): the chosen skin and its arms.
                    let skin = &self.skins.local.skin;
                    crate::render::hand::Hand {
                        left_handed: self.settings.left_handed,
                        hide_sleeves,
                        skin: skin.image.clone(),
                        slim: skin.model.slim(),
                        ..hand
                    }
                }),
                hud_fov,
                alpha as f32,
                self.show_hud,
                self.settings.distortion,
            ),
            rain: scene.rain,
            night_vision: atmosphere.night_vision,
            medium: atmosphere.medium,
            darkness: crate::render::Darkness::of(
                &self.session.vitals.effects,
                alpha as f32,
                self.settings.darkness_effect_scale,
            ),
            lightmap: self.lightmap_inputs(alpha as f32),
            ui,
            portrait,
            // v0.18 Track 2: a menu over the world blurs what is under it.
            blur: blur_from.map_or(0, |_| self.settings.menu_blur),
            ui_under_blur: blur_from.unwrap_or(0),
            spectator_effect: self.spectator_effect(),
        };
        atmosphere.apply(&mut params);
        params.look = self.look(&params, &self.session);
        // v0.18 Track 7: `--panorama` renders each face as a square 90-degree view.
        if self.panorama_face.is_some() {
            params.hand = None;
            params.highlight = None;
            params.ui = Vec::new();
            params.portrait = None;
            params.blur = 0;
            params.ui_under_blur = 0;
        }
        if let Some(icon) = self.world_icon.as_mut() {
            let drawn = self.renderer.stats.visible;
            let settled = self.world.loaded_chunks() > 0 && self.world.pending_jobs() == 0;
            icon.before_frame(&mut self.renderer, drawn, settled);
        }
        benchmark::mark(&mut self.benchmark, 4);
        if self.renderer.capture_pending() {
            let m = self.world.mesh_stats();
            log::info!(
                "Graphics settings: distance={} scale={} enhanced={} improved_fog={} edges={} shadows={:?} reflections={:?} effects={:?} render_scale={}% weather={}% mipmaps={} queue_notices={}",
                self.world.render_distance(),
                self.ui_scale(),
                self.settings.enhanced_graphics,
                self.settings.improved_fog,
                self.settings.edge_smoothing,
                self.settings.sun_shadows,
                self.settings.reflections,
                self.settings.effects,
                self.settings.render_scale,
                self.settings.weather_opacity,
                self.settings.mipmap_levels,
                self.settings.queue_notifications
            );
            log::info!(
                "Mesh workers: submitted={} discarded={} synchronous={} edit_marks={} light_marks={} peak_queue_ms={:.2} peak_result_age_ms={:.2}",
                m.submitted,
                m.discarded,
                m.synchronous,
                m.edit_changes,
                m.light_changes,
                m.max_queue.as_secs_f64() * 1000.,
                m.max_age.as_secs_f64() * 1000.
            );
        }
        let Some(mut frame) = self.renderer.begin_frame() else {
            // Hidden or resized during recovery. Count only rendered frames.
            self.limit_frames();
            return;
        };
        benchmark::mark(&mut self.benchmark, 5);
        self.renderer.draw_view(&mut frame, &params, viewports[0], Some(&self.world));
        self.draw_followers(&mut frame, &scene, &viewports);
        benchmark::mark(&mut self.benchmark, 6);
        self.renderer.end_frame(frame);
        benchmark::mark(&mut self.benchmark, 7);

        // --- Stats ----------------------------------------------------------
        self.frames += 1;
        self.frame_time_sum += (Instant::now() - now).as_secs_f64() - self.renderer.stats.acquire_ms / 1000.0;
        let elapsed = (now - self.stats_since).as_secs_f64();
        if elapsed >= 0.5 {
            // A paused world is drawn only when its menu needs it, which
            // says nothing about how fast it runs: keep the last figures.
            if self.scene() == pacing::Scene::Live {
                self.fps = self.frames as f64 / elapsed;
                self.cpu_ms = self.frame_time_sum / self.frames as f64 * 1000.0;
            }
            self.frames = 0;
            self.frame_time_sum = 0.0;
            self.stats_since = now;
        }
        self.limit_frames();
    }

    /// Max Framerate and Reduce FPS When. Scripted runs (screenshots,
    /// benchmarks) are never held back.
    fn limit_frames(&mut self) {
        if self.settings_path.is_some() && self.benchmark.is_none() {
            let shared = self.agents.host.is_some() || self.lan.host.is_some();
            let cap = self.settings.frame_cap();
            let (idle, minimized) = (self.frame_limit.idle(), self.renderer.minimized());
            let cap = frame_limit::away_cap(cap, self.settings.inactivity_fps, idle, minimized, shared);
            self.frame_limit.wait(cap);
        }
    }
}

/// v0.18 Track 7: rewrites the six captured faces as RGB PNGs (the captures
/// are RGBA with an opaque alpha), the form `assets/panorama/` keeps.
fn finish_panorama(dir: &std::path::Path) -> Result<(), String> {
    for face in 0..6 {
        let path = dir.join(format!("panorama_{face}.png"));
        let result = (|| -> Result<(), String> {
            let file = std::fs::File::open(&path).map_err(|e| e.to_string())?;
            let mut reader = png::Decoder::new(std::io::BufReader::new(file)).read_info().map_err(|e| e.to_string())?;
            let mut buf = vec![0; reader.output_buffer_size().ok_or("too large")?];
            let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
            if info.width != info.height {
                return Err(format!("{} x {} isn't square: give --size a square", info.width, info.height));
            }
            let rgb: Vec<u8> =
                buf[..info.buffer_size()].as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
            let file = std::fs::File::create(&path).map_err(|e| e.to_string())?;
            let mut enc = png::Encoder::new(std::io::BufWriter::new(file), info.width, info.height);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            enc.set_compression(png::Compression::High);
            let mut writer = enc.write_header().map_err(|e| e.to_string())?;
            writer.write_image_data(&rgb).map_err(|e| e.to_string())?;
            writer.finish().map_err(|e| e.to_string())
        })();
        result.map_err(|e| format!("--panorama: {}: {e}", path.display()))?;
        log::info!("panorama face {}", path.display());
    }
    Ok(())
}

/// v0.18 Track 7: the camera for panorama face `face`: its forward
/// direction, and for the up and down faces (which the camera's Y-up view
/// can't look along) a turn of view space from a northward view, so each
/// face comes out with `voxelcraft::title::panorama::FACES`' up.
fn panorama_face_view(face: usize) -> (glam::Vec3, glam::Mat4) {
    use voxelcraft::title::panorama::FACES;
    match face {
        4 => (glam::Vec3::NEG_Z, glam::Mat4::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
        5 => (glam::Vec3::NEG_Z, glam::Mat4::from_rotation_x(std::f32::consts::FRAC_PI_2)),
        _ => (FACES[face].forward, glam::Mat4::IDENTITY),
    }
}

impl Game {
    /// Falling blocks, primed TNT, dropped items and banners near `camera`,
    /// at interpolated positions, but for the one the view is `through`.
    fn block_models(
        &self,
        alpha: f64,
        camera: glam::DVec3,
        view: &voxelcraft::entity::draw_distance::DrawDistance,
        through: Option<Key>,
    ) -> Vec<crate::render::BlockModel> {
        // v1.8 Track 3: a resource pack's model of the state, its random
        // variant seeded as Java seeds it and tinted for the biome there.
        let packed = voxelcraft::resource_pack::models::installed().is_some_and(|p| !p.blocks.ids.is_empty());
        // v1.14 Track 1: without a pack it still marks a block of the world's,
        // which keeps its state where an item turns to its model's facing.
        let loose = |seed: IVec3, at: DVec3| {
            Some(voxelcraft::resource_pack::models::Loose {
                seed: seed.to_array(),
                biome: voxelcraft::world::biome_tint::TintKind::ALL.map(|k| {
                    let tint = || self.world.biome_tint(at.x.floor() as i32, at.z.floor() as i32, k);
                    packed.then(tint).flatten().unwrap_or(k.reference())
                }),
            })
        };
        self.world
            .falling_blocks()
            .iter()
            .enumerate()
            .filter(|&(i, _)| through != Some(Key::Passing(Passing::Falling(i))))
            .map(|(_, f)| crate::render::BlockModel {
                outline: None,
                loose: loose(f.start_pos(), f.pos),
                patterns: None,
                lid: None,
                swing: None,
                min: f.previous_pos.lerp(f.pos, alpha),
                size: 1.0,
                block: f.block,
                sky_light: crate::entity::sky_light(&self.world, f.pos + glam::DVec3::splat(0.5)),
                block_light: self.torch_light(f.pos + glam::DVec3::splat(0.5)),
                yaw: 0.0,
                icon: None,
                orient: None,
                tint: [255; 4],
                glint: false,
                translucent: false,
                mesh: None,
                transform: None,
            })
            .chain(self.mobs.entities.tnt.iter().enumerate().filter(|&(i, _)| through != Some(Key::Tnt(i))).map(
                |(_, t)| {
                    let (overlay, s) = t.drawn(alpha as f32);
                    crate::render::BlockModel {
                        outline: self.model_outline(t.map_data, t.uuid),
                        loose: loose(t.pos.floor().as_ivec3(), t.pos),
                        patterns: None,
                        lid: None,
                        swing: None,
                        min: t.previous_pos.lerp(t.pos, alpha)
                            - glam::DVec3::new(s as f64 / 2.0, (s as f64 - 1.0) / 2.0, s as f64 / 2.0),
                        size: s,
                        block: t.block,
                        sky_light: crate::entity::sky_light(&self.world, t.pos + glam::DVec3::Y * 0.5),
                        block_light: self.torch_light(t.pos + glam::DVec3::Y * 0.5),
                        yaw: 0.0,
                        icon: None,
                        orient: None,
                        tint: [255, 255, 255, overlay.byte()],
                        glint: false,
                        translucent: false,
                        mesh: None,
                        transform: None,
                    }
                },
            ))
            .chain(self.world.moving_piston_drawn(alpha).map(|(block, min, cell)| crate::render::BlockModel {
                outline: None,
                loose: loose(cell, min),
                patterns: None,
                lid: None,
                swing: None,
                min,
                size: 1.0,
                block,
                sky_light: crate::entity::sky_light(&self.world, min + glam::DVec3::splat(0.5)),
                block_light: self.torch_light(min + glam::DVec3::splat(0.5)),
                yaw: 0.0,
                icon: None,
                orient: None,
                tint: [255; 4],
                glint: false,
                translucent: false,
                mesh: None,
                transform: None,
            }))
            .chain(self.item_models(alpha, camera, through))
            .chain(self.banner_models(camera, alpha))
            .chain(self.shulker_models(camera, alpha))
            .chain(self.lid_models(alpha))
            .chain(self.bell_models(alpha))
            .chain(self.pot_wobble_models(alpha))
            .chain(self.decor_models(camera, view, through))
            .collect()
    }
}

/// Adds player models (feet at the given interpolated positions) within
/// fog range of `camera`.
fn push_avatars(
    world: &World,
    players: &[(&Player, DVec3, crate::entity::model::PlayerAppearance, Option<scoreboard::NameTag>)],
    (camera, forward): (DVec3, glam::Vec3),
    fog_end: f32,
    time: f32,
    outlined: bool,
    verts: &mut crate::entity::model::EntityMesh,
) {
    for (player, feet, appearance, tag) in players {
        let (player, feet, appearance) = (*player, *feet, *appearance);
        // A body around the camera (players can share a spot) would fill the view.
        let inside = (camera - feet).with_y(0.0).length() < 0.4 && (feet.y..feet.y + 1.9).contains(&camera.y);
        if !inside && feet.distance_squared(camera) < (fog_end as f64 + 2.0).powi(2) {
            let glow = verts.glow_start();
            let light = (
                crate::entity::sky_light(world, player.eye()),
                world.block_light(player.eye().floor().as_ivec3()) as f32 / 15.0,
            );
            let appearance = crate::entity::model::PlayerAppearance { view: forward, ..appearance };
            crate::entity::model::build_player(player, feet, camera, light, time, appearance, verts);
            verts.glow_end(
                glow.in_color(appearance.outline.unwrap_or(crate::entity::model::WHITE_OUTLINE)),
                appearance.glowing || outlined,
            );
            if appearance.death.is_none()
                && !appearance.invisible
                && let Some(tag) = tag
            {
                crate::entity::model::build_player_name(player, feet, tag.seen(), (camera, forward), light, verts);
            }
        }
    }
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// v1.6 Track 4 (DEF-05): a stack's name for its tooltip and the hotbar:
/// a resource pack's language text for the item's own name (not a custom
/// one), else the game's, capitalized.
///
/// v1.8 Track 5: a custom name keeps its styles, italic unless they say
/// otherwise (`ItemStack.getStyledHoverName`); the caller's colour is the
/// rarity's.
fn item_title(stack: &crate::inventory::Stack) -> voxelcraft::text::Text {
    voxelcraft::content::tooltip::title(stack)
}

/// Single-player pause, as Java's integrated server pauses only while it is
/// not shared: an open pause screen (`Screen.isPauseScreen`) or the credits
/// stop gameplay ticks, unless other players are in this world (the CLI
/// agent server, a LAN host or a LAN client). Controller players' own menus
/// never pause the world; the inventory and container screens, the sign
/// editor, a lectern's book and the console (Java's `ChatScreen`) don't
/// either (v1.0 gap Track 8d).
fn pauses_simulation(screen_open: bool, shared: bool) -> bool {
    screen_open && !shared
}

/// v1.8 Track 4: the text shown when song `song` starts, Java's
/// `Hud.setNowPlaying`: `record.nowPlaying` ("Now Playing: %s") with the
/// song's description, the translation of `jukebox_song.minecraft.<id>`.
/// The game's tunes are its own, so with no language file naming the song
/// the description is the disc's name.
fn now_playing(song: usize) -> String {
    use voxelcraft::resource_pack::{lang, strings};
    let songs = &crate::world::jukebox::SONGS;
    let id = songs[song.min(songs.len() - 1)].id;
    let own = crate::world::jukebox::song_title(song);
    let description = lang::text(&format!("jukebox_song.minecraft.{id}"), &own).into_owned();
    voxelcraft::commands::text::format(&strings::get("record.nowPlaying"), &[description])
}

/// v1.8 Track 4: how long a client tick is for animated textures, or
/// `None` while they hold. Java's `Minecraft.runTick` ticks textures in a
/// frame with a client tick due while `isLevelRunningNormally` (the tick
/// rate manager's `runsNormally`: not under `/tick freeze`, except during
/// a step), and its timer counts ticks `getTickTargetMillis` long: the
/// tick rate's `millisecondsPerTick`, never under 50 ms.
fn texture_tick(rate: &voxelcraft::simulation::tick_rate::TickRate) -> Option<std::time::Duration> {
    rate.runs_normally().then(|| rate.tick_duration().max(crate::render::TEXTURE_TICK))
}

/// v0.18 Track 6: whether a player's body casts a ground shadow: drawn
/// (`Vitals::visible`), not Invisible and not a spectator (Java's
/// `isInvisible` hides both).
pub(crate) fn casts_shadow(
    vitals: &voxelcraft::simulation::survival::Vitals,
    mode: voxelcraft::rules::GameMode,
) -> bool {
    vitals.visible()
        && !vitals.effects.has(voxelcraft::simulation::effects::Effect::Invisibility)
        && mode != voxelcraft::rules::GameMode::Spectator
}

/// v0.18 Track 6: the shadow casters the entity list doesn't hold: the
/// players drawn in this view (at `players`' feet) and the falling blocks,
/// but for the one the view is `through`.
pub(crate) fn shadow_casters(
    world: &voxelcraft::world::World,
    players: impl Iterator<Item = DVec3>,
    alpha: f64,
    through: Option<Key>,
) -> Vec<voxelcraft::entity::shadow::Caster> {
    use voxelcraft::entity::shadow;
    let falling = world.falling_blocks().iter().enumerate();
    let falling = falling.filter(|&(i, _)| through != Some(Key::Passing(Passing::Falling(i))));
    let falling = falling.map(|(_, f)| shadow::falling_block(f.previous_pos.lerp(f.pos, alpha)));
    players.map(shadow::player).chain(falling).collect()
}

#[cfg(test)]
mod standing_tests;

#[cfg(test)]
mod dimension_respawn_tests;

#[cfg(test)]
mod pause_tests {
    use super::*;
    use crate::simulation::FixedClock;
    use std::time::Duration;

    #[test]
    fn menus_pause_only_an_unshared_world_and_resume_without_catching_up() {
        assert!(pauses_simulation(true, false));
        assert!(!pauses_simulation(true, true), "agents or LAN players keep it running");
        assert!(!pauses_simulation(false, false));
        let mut clock = FixedClock::default();
        assert_eq!(clock.advance(Duration::from_millis(500), pauses_simulation(true, false)), 0);
        assert_eq!(clock.advance(Duration::from_millis(200), pauses_simulation(true, true)), 4);
        // Time spent paused is not charged on resume.
        assert_eq!(clock.advance(Duration::from_millis(50), false), 1);
        assert_eq!(clock.paused(), Duration::from_millis(500));
    }

    /// v1.8 Track 4: "Now Playing" is Java's `record.nowPlaying` with the
    /// song's description from the language files, when they name it.
    #[test]
    fn now_playing_reads_the_language() {
        use voxelcraft::resource_pack::lang;
        // The language table is shared by every test of this binary: only
        // these two keys change, and no other test reads them.
        let own = crate::world::jukebox::song_title(0);
        assert_eq!(now_playing(0), format!("Now Playing: {own}"));
        let id = crate::world::jukebox::SONGS[0].id;
        lang::set(
            [
                (format!("jukebox_song.minecraft.{id}"), "A Pack's Song".to_string()),
                ("record.nowPlaying".to_string(), "On the jukebox: %s".to_string()),
            ]
            .into(),
        );
        assert_eq!(now_playing(0), "On the jukebox: A Pack's Song");
        assert_eq!(now_playing(1), format!("On the jukebox: {}", crate::world::jukebox::song_title(1)));
        lang::set(Default::default());
    }

    /// v1.8 Track 4: `/tick freeze` holds animated textures, a step lets
    /// them run, `/tick rate` under 20 slows them and over 20 doesn't
    /// speed them up (Java's `getTickTargetMillis`).
    #[test]
    fn textures_tick_with_the_level() {
        use voxelcraft::simulation::tick_rate::TickRate;
        let mut rate = TickRate::default();
        rate.tick();
        assert_eq!(texture_tick(&rate), Some(Duration::from_millis(50)));
        rate.set_rate(10.0);
        assert_eq!(texture_tick(&rate), Some(Duration::from_millis(100)));
        rate.set_rate(40.0);
        assert_eq!(texture_tick(&rate), Some(Duration::from_millis(50)));
        rate.set_frozen(true);
        rate.tick();
        assert_eq!(texture_tick(&rate), None);
        assert!(rate.step(1));
        rate.tick();
        assert_eq!(texture_tick(&rate), Some(Duration::from_millis(50)));
        rate.tick();
        assert_eq!(texture_tick(&rate), None);
    }

    #[cfg(unix)]
    #[test]
    fn worlds_with_linked_folders_are_not_opened() {
        let root = std::env::temp_dir().join(format!("voxelcraft-linked-world-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let world = root.join("shared");
        std::fs::create_dir_all(&world).unwrap();
        std::fs::create_dir_all(root.join("elsewhere")).unwrap();
        assert_eq!(linked_world(&world, "shared"), None);
        std::os::unix::fs::symlink("../elsewhere", world.join("end")).unwrap();
        let why = linked_world(&world, "shared").unwrap();
        assert!(why.contains("\"shared\"") && why.contains("\"end\" folder"), "{why}");
        assert!(root.join("elsewhere").is_dir(), "the link's target is left alone");
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn unreadable_levels_are_not_opened() {
        let unreadable_level =
            |storage: &Storage, replacing| read_level(storage, replacing).err().map(|e| e.message().to_owned());
        let dir = std::env::temp_dir().join(format!("voxelcraft-unreadable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let storage = Storage::new(dir.clone());
        assert_eq!(unreadable_level(&storage, false), None, "no world yet: create one");
        std::fs::write(dir.join("level.txt"), "seed=12\nname=ok\n").unwrap();
        assert_eq!(unreadable_level(&storage, false), None);
        std::fs::write(dir.join("level.txt"), "seed=not-a-number\n").unwrap();
        assert!(unreadable_level(&storage, false).unwrap().contains("bad seed"));
        assert_eq!(unreadable_level(&storage, true), None, "--new and new worlds replace it on purpose");
        // v1.0 Track 1: a level file cut off partway, or lost with only its
        // saved chunks left, is refused too.
        std::fs::write(dir.join("level.txt"), "seed=12\nname=o").unwrap();
        assert!(unreadable_level(&storage, false).unwrap().contains("cut off"));
        std::fs::remove_file(dir.join("level.txt")).unwrap();
        std::fs::write(dir.join("chunks.bin"), b"VXC2").unwrap();
        assert!(unreadable_level(&storage, false).unwrap().contains("missing"));
        std::fs::write(dir.join("level.txt_old"), "seed=12\nname=ok\n").unwrap();
        assert!(
            unreadable_level(&storage, false).unwrap().contains("level.txt is missing"),
            "the kept copy isn't used unasked"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// Which button a Toggle-mode press is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ToggleAction {
    Attack,
    Use,
}

/// The button edges one Toggle-mode press makes, as (pressed, is attack),
/// given whether the button was toggled on and whether an item is in use.
/// `Minecraft.handleKeybinds` with a `ToggleKeyMapping`: a press that turns
/// Attack on clicks it (`startAttack`) and holds it; one that turns it off
/// still clicks, then `continueAttack(false)` stops mining. Use turning on
/// clicks (`startUseItem`) and holds; turning off while an item is in use
/// swallows the click and releases the item (`releaseUsingItem`), and
/// otherwise uses once more and stops repeating.
pub(crate) fn toggled_presses(action: ToggleAction, down: bool, using_item: bool) -> Vec<(bool, bool)> {
    let attack = action == ToggleAction::Attack;
    match (attack, down) {
        (_, false) => vec![(true, attack)],
        (true, true) => vec![(true, true), (false, true)],
        (false, true) if using_item => vec![(false, false)],
        (false, true) => vec![(true, false), (false, false)],
    }
}

#[cfg(test)]
mod toggle_tests {
    use super::{ToggleAction, toggled_presses};

    /// v1.0 Track 9: Toggle mode turns a press into Java's click plus the
    /// flipped held state; the controller's triggers use the same table.
    #[test]
    fn toggled_presses_follow_javas_click_then_held_state() {
        // Turning on: one press edge, held afterwards.
        assert_eq!(toggled_presses(ToggleAction::Attack, false, false), [(true, true)]);
        assert_eq!(toggled_presses(ToggleAction::Use, false, true), [(true, false)]);
        // Turning Attack off still clicks once, then stops mining.
        assert_eq!(toggled_presses(ToggleAction::Attack, true, false), [(true, true), (false, true)]);
        // Turning Use off releases a drawn bow or food without a new use ...
        assert_eq!(toggled_presses(ToggleAction::Use, true, true), [(false, false)]);
        // ... and otherwise places or uses once more before stopping.
        assert_eq!(toggled_presses(ToggleAction::Use, true, false), [(true, false), (false, false)]);
    }
}
