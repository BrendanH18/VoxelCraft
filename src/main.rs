#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod audio;
mod bench;
mod check_mod;
mod data;
mod display_error;
mod launch;
mod render;
mod update;

use voxelcraft::{
    color, crafting, enchant, entity, inventory, item, knockback, mesh, mining, particles, physics, player, simulation,
    weapons, world,
};

use winit::event_loop::{ControlFlow, EventLoop};

pub struct Args {
    pub seed: Option<u64>,
    /// v1.14 Track 0: `--world-type` and `--no-structures`, for a world the
    /// command line creates ([`app::world_options`]).
    pub world_type: Option<world::world_type::WorldKind>,
    pub no_structures: bool,
    /// Java's server's `--bonusChest`: a new world starts with a bonus chest.
    pub bonus_chest: bool,
    /// v1.11 Track 0: `--server [DIR]`: run the world in DIR (the current
    /// folder by default) as a dedicated server ([`app::server`]).
    pub server: Option<std::path::PathBuf>,
    /// `--port <n>` with `--server`: the port in place of 25565 (0 chooses a
    /// free one), as Java's server's `--port` overrides `server-port`.
    pub server_port: Option<u16>,
    /// v1.13 Track 0: `--mods-dir <folder>`: mods from here in place of the
    /// data folder's (or the server folder's) `mods`.
    pub mods_dir: Option<std::path::PathBuf>,
    /// `--no-mods`: load none.
    pub no_mods: bool,
    /// v1.13 Track 9: `--allow-missing-mods`: the dedicated server opens
    /// its world without mods the world was last saved with.
    pub allow_missing_mods: bool,
    /// Java's dedicated-server recovery switch, vanilla data only.
    pub safe_mode: bool,
    pub host_lan: Option<std::net::SocketAddr>,
    pub join: Option<String>,
    pub profile: Option<String>,
    pub agent_listen: Option<std::net::SocketAddr>,
    pub agent_token: Option<String>,
    pub agent_cheats: bool,
    /// `--lan-cheats`: LAN players may use cheat commands (Open to LAN's
    /// Command Access, while the world allows commands).
    pub lan_cheats: bool,
    /// `--allow-commands`: turn the world's Allow Cheats on (v1.0 R17d).
    pub allow_commands: bool,
    /// `--lan-pvp`: LAN players can hurt each other (Open to LAN's PvP).
    pub lan_pvp: bool,
    pub open_console: bool,
    /// `--cursor X,Y`: where the mouse starts, in window pixels, so a
    /// capture can show what a hover shows (v1.8 Track 5).
    pub cursor: Option<(f32, f32)>,
    /// `--split-screen`: agent profiles to follow in extra views.
    pub split_screen: Vec<String>,
    /// `--split-layout side`: two views side by side.
    pub split_side: bool,
    /// `--world`: load this save directly instead of showing the title screen.
    pub world: Option<String>,
    pub data_dir: Option<std::path::PathBuf>,
    /// `--no-update-check`: don't ask GitHub for a newer release this session.
    pub no_update_check: bool,
    /// `--update-source <dir>`: read releases from a local fixture folder.
    pub update_source: Option<std::path::PathBuf>,
    /// `--update-now`: with `--update-source`, install an offered update
    /// without waiting for a click (update tests).
    pub update_now: bool,
    /// Overrides the saved option for this session.
    pub render_distance: Option<i32>,
    pub no_vsync: bool,
    pub enhanced_graphics: Option<bool>,
    pub sun_shadows: Option<render::Quality>,
    pub reflections: Option<render::Quality>,
    pub edge_smoothing: Option<bool>,
    pub graphics_effects: Option<render::Effects>,
    /// `--render-scale 50..100`: Render Scale in percent, for the session.
    pub render_scale: Option<u8>,
    pub weather_opacity: Option<u8>,
    pub queue_notifications: Option<bool>,
    /// v1.9 Track 8: `--improved-fog on|off` (scripted captures read no
    /// options file).
    pub improved_fog: Option<bool>,
    pub new_world: bool,
    pub bench: bool,
    /// `--bench-tick SCENE`: the headless tick and streaming benchmark
    /// (`voxelcraft::tick_bench`), its JSON report on stdout.
    pub bench_tick: Option<String>,
    /// `--bench-seconds S` and `--bench-warmup S` for `--bench-tick`.
    pub bench_seconds: f64,
    pub bench_warmup: f64,
    /// `--bench-entity-cull java|fog` for `--bench-tick` (v1.0 Track 2).
    pub bench_entity_cull: voxelcraft::tick_bench::EntityCull,
    pub screenshot: Option<String>,
    /// Session-only perspective for screenshot inspection.
    pub camera: voxelcraft::camera::CameraMode,
    pub ride: Option<String>,
    pub bench_render: bool,
    pub benchmark_scene: Option<String>,
    pub benchmark_output: Option<std::path::PathBuf>,
    pub benchmark_duration: f64,
    pub benchmark_warmup: f64,
    /// Draw benchmark frames to an offscreen image and present nothing: comparison runs only.
    pub benchmark_offscreen: bool,
    /// `--benchmark-frame-latency`: the surface's maximum frame latency.
    pub benchmark_frame_latency: u32,
    /// `--benchmark-window-mode`: windowed, borderless or exclusive.
    pub benchmark_window_mode: &'static str,
    /// Time each benchmark frame on the GPU where supported (`--benchmark-no-gpu-timestamps` turns it off).
    pub benchmark_gpu_timestamps: bool,
    pub physical_size: Option<(u32, u32)>,
    pub debug_overlay: bool,
    pub mode: Option<app::GameMode>,
    pub open_inventory: bool,
    /// Open the targeted villager after its first job claim (screenshots).
    pub open_trading: bool,
    /// v1.0 R17c: open the held book once loaded (screenshots).
    pub open_book: bool,
    /// v1.0 R17c: `--main-hand left|right` for this session (captures).
    pub left_handed: Option<bool>,
    /// v1.5 Track 6 (DEF-04): `--skin <png>` and `--skin-model wide|slim`
    /// for this session (captures), never saved.
    pub skin: Option<std::path::PathBuf>,
    pub skin_model: Option<voxelcraft::entity::player_skin::ArmModel>,
    /// v1.6 Track 4 (DEF-05): `--resource-pack <folder or zip>`, packs
    /// selected above the saved ones for this session (captures), never
    /// saved (repeatable).
    pub resource_packs: Vec<std::path::PathBuf>,
    /// v1.8 Track 4 (DEF-05): `--lang <code>`: the language for this
    /// session in place of the saved `lang` option, never saved (captures).
    pub lang: Option<String>,
    /// Seat a virtual controller player with this screen open (screenshots).
    pub pad_player: Option<String>,
    /// Resolve against this world's packs before seating a virtual controller.
    pub pad_dimension: Option<String>,
    pub inventory_search: Option<String>,
    /// Start with the pause menu or options screen open (screenshots).
    pub open_menu: Option<String>,
    /// v1.4 Track 3, `--advancement`: advancements the player starts with,
    /// and how many of their requirements are met (captures).
    pub advancements: Vec<(voxelcraft::advancement::AdvancementId, usize)>,
    /// `--advancement-view`: open the advancement screen on this tab, or on
    /// this advancement's card (captures).
    pub advancement_view: Option<String>,
    /// `--toast`: advancement toasts that stay on screen (captures).
    pub toasts: Vec<voxelcraft::advancement::AdvancementId>,
    /// Starting time of day, 0..1 (0 sunrise, 0.25 noon, 0.75 midnight).
    pub time: Option<f64>,
    /// `--weather`: start raining (true) or clear (false).
    pub weather: Option<bool>,
    /// `--weather thunder`: start a thunderstorm (with `weather` raining).
    pub thunder: bool,
    /// `--gui-scale`: the GUI Scale of a scripted run (0 is Auto).
    pub gui_scale: Option<u32>,
    /// `--open-recipe-book`: start with the recipe book open (screenshots).
    pub open_recipe_book: bool,
    /// v1.12 Track 7: `--recipe-alternatives <item>`: with the book open,
    /// show the alternatives of the button making this item (screenshots).
    pub recipe_alternatives: Option<String>,
    /// `--creative-tab`: open the creative inventory on this Java tab id (screenshots).
    pub creative_tab: Option<&'static str>,
    /// `--hardcore`: a new world is a Hardcore world.
    pub hardcore: bool,
    /// `--gamerule name=value`: rules set on the world once loaded (repeatable).
    pub gamerules: Vec<(String, String)>,
    /// Resolved against the world's packs after opening its selection.
    pub dimension: Option<String>,
    /// Blocks to set once the world has loaded (debugging/screenshots).
    pub place: Vec<(glam::IVec3, world::block::Block)>,
    /// `--command`: console lines to run once the scene is placed
    /// (debugging/screenshots).
    pub commands: Vec<String>,
    /// v1.14 Track 9, `--press`: keys to press before the screenshot.
    pub press: Vec<app::scripted_keys::Chord>,
    /// `--sign`: front text for signs placed with `--place` (screenshots).
    pub signs: Vec<(glam::IVec3, [String; 4])>,
    /// v1.0 second gap round R5: `--pot x,y,z,back|left|right|front`, the
    /// sides of a decorated pot placed there (captures of sherd faces). The
    /// player also gets the pot as an item (v1.4 Track 4).
    pub pots: Vec<(glam::IVec3, [Option<item::Item>; 4])>,
    /// Opens the container at this block once loaded (screenshots).
    pub open_block: Option<glam::IVec3>,
    /// Debug cart placements on rails once the world loads.
    /// `--cart` vehicles, and whether a furnace cart starts lit.
    pub carts: Vec<(entity::minecart::CartKind, glam::IVec3, bool)>,
    /// `--decor`: a decoration placed against a block face, with what it holds.
    pub decor: Vec<(glam::IVec3, glam::IVec3, item::Item, Option<item::Item>)>,
    /// `--brush`: accepted brush strokes on a suspicious block's face.
    pub brush: Vec<(glam::IVec3, glam::IVec3, u8)>,
    /// v1.0 gap Track 8c, `--projectile`: an arrow (false) or trident (true)
    /// stuck in the top of a block, and whether it burns.
    pub projectiles: Vec<(bool, glam::IVec3, bool)>,
    /// Mobs to spawn once the world has loaded (y = i32::MIN: surface).
    /// The optional armor material forces a full set on a zombie or skeleton.
    pub spawn: Vec<(entity::MobKind, glam::IVec3, Option<entity::armor::Equipped>)>,
    /// `--spawn allay,x,y,z,item`: the item a spawned allay holds (by index);
    /// any other mob holds it in its main hand.
    pub spawn_held: Vec<(usize, item::Item)>,
    /// `--spawn kind,x,y,z,baby`: spawned mobs that are babies (by index).
    pub spawn_baby: Vec<usize>,
    /// R13b, `--spawn kind,x,y,z,captain`: spawned raiders made patrol
    /// captains with the ominous banner on their heads (by index).
    pub spawn_captain: Vec<usize>,
    /// v1.1 Track 3, `--spawn-effect`: an effect on the `--spawn` before it
    /// (by index), for the outline captures.
    pub spawn_effects: Vec<(usize, voxelcraft::simulation::effects::Active)>,
    /// v1.1 Track 3, `--spawn-trial`: trial chamber armor of a material on
    /// the `--spawn` before it (by index), with its trims.
    pub spawn_trial: Vec<(usize, entity::armor::ArmorKind)>,
    /// v1.0 gap Track 7e, `--spawn villager,x,y,z,type[:profession[:level]]`:
    /// a spawned villager's or zombie villager's type, job and level (by
    /// index), for the capture scenes' outfits; R11b: a farm animal's
    /// climate variant (`cold`, `warm` or `temperate`); v1.12 Track 4: a
    /// mount's look ([`entity::mounts::Look`]); v1.14 Track 11: a monster's
    /// or boss's ([`entity::Mob::pose_monster_for_capture`]).
    pub spawn_villager: Vec<(usize, String)>,
    /// Seconds to keep running after loading before `--screenshot`.
    pub wait: f64,
    /// `--animation-time`: hold the animation clock here, so captures can be compared.
    pub animation_time: Option<f32>,
    /// v1.14 Track 11: `--spawn-dragon`: an Ender Dragon hovering at its
    /// feet's position with Java yaw, dying for this many ticks already.
    pub spawn_dragon: Vec<(glam::DVec3, f32, u32)>,
    /// `--still-mobs`: landed mobs hold still facing the camera, for comparable captures.
    pub still_mobs: bool,
    /// `--turn`: with `--screenshot`, degrees per second the camera turns
    /// into the captured frame, to show camera motion (Enhanced graphics).
    pub turn: Option<f32>,
    /// v1.0 second gap round R8b: `--gateway-age`: with `--screenshot`, every
    /// End gateway of the fight takes this age when the world has settled,
    /// so a capture shows its beam (a new gateway's lasts 200 ticks).
    pub gateway_age: Option<u64>,
    /// v1.0 gap Track 8d: `--burning`, for captures of Java's flame: the
    /// player starts alight for ten minutes and still mobs hold still
    /// burning.
    pub burning: bool,
    /// v1.14 Track 7: `--show`, for captures of something being done.
    pub show: Vec<app::Show>,
    /// v0.18 Track 7: `--panorama DIR`, with `--screenshot`: render the six
    /// title panorama faces from the pose into DIR before the screenshot.
    pub panorama: Option<std::path::PathBuf>,
    /// v1.0 gap track 6: `--item-review DIR`, with `--screenshot`: contact
    /// sheets of every item's icon, dropped and held models, and the range
    /// of `Item::all_items` (`--item-review-range FROM-TO`) to show.
    pub item_review: Option<std::path::PathBuf>,
    pub item_review_range: Vec<(usize, usize)>,
    /// v0.18 Track 7: `--world-icon`: take the world's icon in a scripted
    /// run too (by the usual rule), waiting for it before `--screenshot` exits.
    pub world_icon: bool,
    /// x,y,z,yaw_deg,pitch_deg
    pub pose: Option<[f64; 5]>,
    /// Starting health / air overrides (debugging/screenshots).
    pub health: Option<f32>,
    pub air: Option<f32>,
    pub food: Option<f32>,
    /// Starting experience level (`--xp`).
    pub xp: Option<u32>,
    /// Statistics to start with, as saves write them (`--stats`).
    pub stats: Option<String>,
    /// Status effects to start with (`--effect`).
    pub effects: Vec<voxelcraft::simulation::effects::Active>,
    /// Experience orbs (points each) spawned in front of the player once loaded.
    pub orbs: Vec<u32>,
    /// Items added to the inventory at startup (debugging/screenshots).
    pub give: Vec<(item::Item, u8)>,
    /// Armor worn at startup (`--wear`).
    pub wear: Vec<item::Item>,
    /// v1.0 final track F1: the off-hand stack at startup (`--offhand`).
    pub offhand: Option<item::Item>,
    /// Enchantments put on the first stack given (`--enchant`).
    pub enchants: Vec<(enchant::Enchantment, u8)>,
    /// Dyes mixed into the first hotbar stack and the worn armor (`--dye`).
    pub dyes: Vec<voxelcraft::color::DyeColor>,
    /// Items thrown in front of the player once the world has loaded.
    pub drop: Vec<(item::Item, u8)>,
    /// Sound: start muted, master volume 0..1, dump WAVs and exit.
    pub mute: bool,
    /// Start with the HUD hidden (F1), for clean screenshots.
    pub no_hud: bool,
    pub volume: Option<f32>,
    pub export_sounds: bool,
    pub export_music: bool,
}

const USAGE: &str = "\
voxelcraft [options]
  --server [DIR]           run the world in DIR/world (the current folder by
                           default; created if missing) as a dedicated server:
                           no window or local player, LAN guests join on
                           port 25565; DIR/server.properties configures it
                           and DIR/logs keeps its log; `stop` or end of
                           input saves and exits (Ctrl+C or SIGTERM too, but
                           not on Windows), other input lines run as commands
  --port <n>               with --server: listen on this port in place of
                           server-port (0 chooses one)
  --safeMode               with --server: load only the vanilla data pack,
                           and run no mod's code
  --allow-missing-mods     with --server: open the world even if mods it was
                           last saved with are missing, off or refused, or
                           have another major version; without this the
                           server says which and doesn't start
  --host-lan <IP:PORT>     open a desktop world to LAN (0.0.0.0:0 chooses a port)
  --join <HOST:PORT>       join a LAN world; never writes its save
  --lan-cheats             with --host-lan: allow LAN players cheat commands
                           (needs the world's Allow Cheats; turns it on in a
                           world the command line creates)
  --allow-commands         turn the world's Allow Cheats on (new worlds take
                           Java's default: on for Creative, off otherwise)
  --lan-pvp                with --host-lan: players can hurt each other
  --profile <name>         local LAN identity (restored on reconnect)
  --agent-listen <IP:PORT>  host CLI players (default recommended: 127.0.0.1:4242)
  --agent-token <token>    shared token (required for LAN, at least 16 characters)
  --agent-cheats           permit agents to use give, gamemode, tp and world commands
                           (needs the world's Allow Cheats; turns it on in a
                           world the command line creates)
  --open-console          start with the slash command console open
  --split-screen <names>  follow these agent players (comma-separated, up to 3)
                          in split-screen views; /splitscreen changes it in game
  --split-layout <stacked|side>  two views top/bottom (default) or side by side
  --seed <n>        world seed (new worlds only)
  --world-type <id>  the type of a world the command line creates, by Java's
                    preset id: normal, large_biomes, amplified, flat,
                    single_biome_surface or debug_all_block_states.
                    flat=<preset or layers;biome> and
                    single_biome_surface=<biome> customize it. A server has
                    level-type in server.properties
  --no-structures   create it without structures
  --bonusChest      create it with a bonus chest (a server's new world, too)
  --world <name>    load or create this save, skipping the title screen
                    (letters, digits, - or _)
  --data-dir <dir>  override the per-user data folder (saves and logs)
  --mods-dir <dir>  use the mods in this folder instead of the data folder's
                    (or, with --server, the server folder's) mods folder
  --no-mods         load no mods
  --check-mod <folder or zip>...  as the first option: say what is in a mod and
                    what is wrong with it, and exit with 1 if anything is.
                    Give the mods it requires too
  --version         show the game version
  --no-update-check don't check for a newer release this session
  --update-source <dir>  read updates from a local release folder (testing)
  --update-now      with --update-source: install an offered update at once
  --rd <chunks>     render distance in 32-block chunks (default: 8, or the
                    saved option)
  --new             ignore any existing save and start a fresh world (in
                    --world, default: world)
  --no-vsync        uncapped frame rate
  --graphics <m>   enhanced (default) or classic lighting and water
  --sun-shadows <off|medium|high>  Sun and moon shadows in Enhanced
  --reflections <off|medium|high>  Water reflections in Enhanced
  --edge-smoothing <on|off>  Smooth diagonal world edges in Enhanced (default off)
  --graphics-effects <list>
                    Enhanced effects for this session: off, medium or high, then NAME=VALUE
                    exceptions, as in --graphics-effects off,bloom=high
  --render-scale <50..100>  Enhanced world resolution in percent of the window, in steps of 5
  --weather-opacity <25..100>  Visibility of falling rain and snow in percent
  --queue-notices <on|off>  Wait for space above containers before showing new notices
  --improved-fog <on|off>  Improved Fog for this session (Video Settings)
  --bench           headless terrain generation + meshing benchmark
  --bench-render    load the world, render a 360° sweep offscreen, report frame times
  --creative, --survival  game mode (default: survival, or the saved mode)
  --f3              start with the debug overlay open
  --inventory-search <text>  initial inventory search query
  --open-trading    open a targeted villager once it claims a job (screenshots)
  --open-book       open the held book and quill or written book once loaded
                    (screenshots)
  --main-hand <h>   left or right: Main Hand for this session, never saved
  --skin <png>      a 64 x 64 or 64 x 32 skin file for this session, never saved
  --skin-model <m>  wide or slim: the skin's arms for this session, never saved
  --resource-pack <path>  a resource pack folder or .zip selected on top for this
                    session, never saved (repeatable)
  --lang <code>     the language for this session (one a selected resource pack
                    supplies), never saved
  --open-inventory  start with the inventory screen open (screenshots)
  --cursor <x,y>    start with the mouse at these window pixels (screenshots of hovers)
  --open-recipe-book  start with the recipe book open, in the inventory or
                    beside --open-block's crafting table (screenshots)
  --recipe-alternatives <item>  with the book open, show the alternatives of
                    the button that makes this item (screenshots)
  --creative-tab <id>  open the creative inventory on this Java tab
                    (building_blocks ... search ... inventory; screenshots)
  --gui-scale <auto|n>  GUI Scale for a scripted run, which ignores saved
                    options (n is capped at what fits the window)
  --hardcore        a new world is a Hardcore world (with --health 0, the
                    Hardcore death)
  --gamerule r=v    set a game rule once the world loads (repeatable; e.g.
                    advance_time=false holds --time for captures)
  --pad-player <s>  seat a controller player holding a copy of your
                    inventory, advancements, statistics and toasts, with
                    play, pause, inventory, crafting, palette (creative),
                    advancements or statistics open
                    (screenshots)
  --pad-dimension <d>  place --pad-player at your pose in overworld, nether,
                    end or a pack's namespace:path (screenshots only)
  --open-menu <m>   start with a menu open (screenshots): pause, options, skin, video,
                    sound, controls, mouse, keybinds, accessibility, chat, resourcepacks,
                    language, mods, mod (the first one's page), world or lan in a world; title,
                    select, create, create-world, create-more, create-flat, create-flat-presets,
                    create-biome, edit, recreate, backup, missing-mods, pack-error, multiplayer,
                    direct or mods-differ on the title screens (edit, recreate, backup and
                    missing-mods use --world's save, else the last played; pack-error and
                    mods-differ show a sample; the create screens take --world-type)
  --open-block x,y,z  open the crafting table, furnace, chest, brewing stand,
                    enchanting table, anvil, smithing table or another
                    workstation, a lectern, or the editor for a sign, command
                    block, structure block or jigsaw. Runs after --place and
                    --command (screenshots)
  --place x,y,z,b   set a block once loaded (repeatable; y may be ~ for the
                    terrain surface, e.g. 0,~,0,water; b may be a raw block id)
  --command <line>  run a console command once the scene is placed
                    (repeatable; e.g. --command '/title @a title Hello')
  --press <keys>    press keys once the screenshot scene loads, by Java's names
                    (repeatable; e.g. f3+b, 1, mouse.left; f3+f4+ stays held)
  --sign x,y,z,text write a sign's front text once placed, lines split by |
                    (repeatable; e.g. --sign 0,90,0,Hello|World)
  --health <0..20>  starting health in half hearts (0 opens the death screen)
  --air <0..15>     starting air in seconds
  --food <0..20>    starting hunger in half drumsticks (no saturation)
  --xp <level>      starting experience level
  --stats <list>    starting statistics, such as jump=12,mined:stone=40
  --effect e[,s[,a[,flag...]]]  start with a status effect for s seconds
                    (default 30, or `infinite`) at amplifier a (default 0),
                    with flags ambient, hideparticles, hideicon (repeatable)
  --orbs <points>   spawn experience orbs worth that many points in front of
                    the player once loaded (repeatable)
  --advancement id[,n]  start with an advancement, or n of its requirements
                    (repeatable, or several in one quoted value)
  --advancement-view id  open the advancement screen on a tab (nether) or an
                    advancement's card (nether/find_fortress)
  --toast id        keep an advancement's toast on screen (repeatable)
  --give item[,n]   add n (default 1) of an item to the inventory at startup
                    (repeatable; e.g. --give iron_pickaxe --give coal,16)
  --drop item[,n]   throw n of an item in front of the player once loaded
                    (repeatable; like --give)
  --wear item       put on a piece of armor or a head at startup (repeatable)
  --offhand item    hold one of an item in the off-hand at startup
  --enchant e[,l]   enchant the first hotbar stack (or a book there) with
                    level l (default 1) of enchantment e (repeatable)
  --dye c[,c...]    dye the first hotbar stack and the worn armor, when
                    dyeable, with these dyes mixed (e.g. --dye red,blue)
  --cart x,y,z,kind spawn a cart on rails, or a named boat/raft (repeatable)
  --projectile arrow|trident,x,y,z[,fire] an arrow or trident stuck in the top of a block, burning with fire (repeatable)
  --decor x,y,z,face,item[,held]
                    hang an item frame or painting on, or stand an armor stand
                    against, face up|down|north|south|east|west of block x,y,z;
                    a frame holds `held`, a stand wears it (repeat it for a
                    stand's next piece); an End crystal stands anywhere
                    (repeatable)
  --brush x,y,z,face,strokes
                    brush a suspicious block from that face (1-9 strokes,
                    loot added if it has none; repeatable, screenshots)
  --show what       keep something going for a screenshot (repeatable):
                    player,name,x,y,z,yaw[,item[,off]] another player there;
                    use,ticks[,off][,player] the held item in use for so long;
                    totem,ticks a totem spinning; players[,name=ms...] the
                    Tab list; hotbar,text; saving; asleep; sneak,player;
                    distortion,percent the Distortion Effects option;
                    fov_effects,percent the FOV Effects option;
                    fly,what,x,y,z[,dx,dy,dz][,fire] something held in the
                    air, as arrow, trident:glint, splash_potion:poison,
                    firework_rocket:shot, experience_orb:40 or
                    fishing_bobber:player; stuck,count[,player] arrows
                    stuck in a player
  --ride name      ride a scripted boat or saddled/tamed animal (screenshots)
  --spawn kind,x,y,z[,material[,glint]]
                    spawn a mob once loaded (repeatable; any mob name, such as
                    zombie or magma_cube; y may be ~
                    for the terrain surface, e.g. zombie,4,~,10). material
                    (leather, chainmail, iron, gold, diamond, netherite) and
                    glint equip a zombie or skeleton; allay,x,y,z,item gives
                    an allay an item to hold, and any other mob that item in
                    its main hand; kind,x,y,z,captain makes a raider a captain
                    with the ominous banner; kind,x,y,z,baby[,item] spawns a baby (holding
                    the item); villager,x,y,z,type[:job[:level]]
                    dresses a villager or zombie villager (with baby, armor
                    or an item in the other field); chicken|cow|pig,x,y,z,
                    cold|warm sets a farm animal's climate variant;
                    wolf,x,y,z[,baby],variant[:tame|:angry] a wolf's coat
                    (pale, woods, rusty, ...) and the host's tame or an angry wolf;
                    salmon,x,y,z,small|medium|large a salmon's size,
                    tropical_fish,x,y,z,pattern[:body[:pattern colour]] a
                    tropical fish's variety (kob:orange:white), axolotl,x,y,z
                    [,baby],lucy|wild|gold|cyan|blue|dead its colour or its
                    playing dead, pufferfish,x,y,z,half|puffed, glow_squid,
                    x,y,z,dark and turtle,x,y,z,egg
  --wait <secs>     with --screenshot: keep simulating this long first
  --animation-time <secs>  hold the animation clock (idle animations, clouds, water) at this time, for comparable captures
  --spawn-dragon <x,y,z,yaw[,death]>  an Ender Dragon hovering there, or that many ticks into its death
  --still-mobs      landed mobs stop moving and face the starting camera, for comparable captures
  --turn <deg/s>    with --screenshot: the camera turns at this rate into the captured frame, which
                    keeps the --pose view (shows motion blur and temporal smoothing in motion)
  --spawn-effect EFFECT[,SECONDS|infinite[,AMPLIFIER[,FLAGS]]]
                    give the mob of the --spawn before it an effect (as --effect)
  --spawn-trial chainmail|iron|diamond
                    dress the mob of the --spawn before it in trial chamber armor with its trims
  --gateway-age <ticks>  with --screenshot: End gateways take this age once the world settles, to show their beams
  --panorama <dir>  with --screenshot and a square --size: render the title
                    panorama's six faces (panorama_0..5.png) from the --pose
                    position into dir first
  --item-review <dir>  with --screenshot: contact sheets (items-NN.png) of
                    every item's icon, dropped model and held model, one
                    tile each, staged ahead of the --pose position
  --item-review-range <n|from-to,...>  only these items (indices into the
                    full item list, as the sheets number them)
  --world-icon      take the world's icon.png even in a scripted run
  --time <0..1>     starting time of day (0 sunrise, 0.25 noon, 0.5 sunset, 0.75 midnight)
  --weather <w>     start with clear skies, rain or a thunderstorm (clear,
                    rain, thunder)
  --dimension <d>   start in overworld, nether, end or a pack's namespace:path
                    (custom levels keep your position unless --pose is given)
  --screenshot <f>  wait for the world to load, save a PNG and exit
  --camera <first|third|front>  starting camera perspective (F5 cycles in game)
  --pose x,y,z,yaw,pitch  start flying at this position (degrees)
  --mute            start with sound muted (M toggles in game)
  --no-hud          start with the HUD and hand hidden (F1 toggles in game)
  --volume <0..1>   master volume (default: 1, or the saved option)
  --export-sounds   write every synthesized sound to target/sounds/*.wav with stats, and exit
  --benchmark-scene <SCENES> run live scene
  --benchmark-output <file.json>  write frame samples and statistics
  --benchmark-duration <seconds>  sample period (default 60)
  --benchmark-warmup <seconds>    warm-up after loading (default 10)
  --benchmark-offscreen           draw the scene offscreen and present nothing (comparison only, never gate evidence)
  --benchmark-frame-latency <1..3>  surface frame latency (default 2; on Metal 1 means two drawables, 2 or 3 three)
  --benchmark-window-mode <windowed|borderless|exclusive>  window mode for the run (default windowed)
  --benchmark-no-gpu-timestamps   don't time frames on the GPU (on by default where supported)
  --size <WIDTHxHEIGHT> physical render resolution (benchmark default 1920x1080)
  --validate-assets validate embedded original resources and exit\n  --export-music    render original seeded music to target/music/*.wav with stats, and exit";

fn usage() -> String {
    USAGE.replace("<SCENES>", &format!("<{}>", voxelcraft::performance::SCENES.join("|")))
}

fn parse_args() -> Result<Args, String> {
    parse_args_from(std::env::args().skip(1))
}

/// A benchmark length in seconds: finite and not negative, so the run ends.
fn finite_seconds(text: &str) -> Option<f64> {
    text.parse::<f64>().ok().filter(|s| s.is_finite() && *s >= 0.0)
}

/// Parses command-line arguments (without the program name).
pub(crate) fn parse_args_from(arguments: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut args = Args {
        seed: None,
        world_type: None,
        no_structures: false,
        bonus_chest: false,
        server: None,
        server_port: None,
        allow_missing_mods: false,
        safe_mode: false,
        mods_dir: None,
        no_mods: false,
        host_lan: None,
        join: None,
        profile: None,
        agent_listen: None,
        agent_token: None,
        agent_cheats: false,
        lan_cheats: false,
        allow_commands: false,
        lan_pvp: false,
        open_console: false,
        cursor: None,
        split_screen: Vec::new(),
        split_side: false,
        world: None,
        data_dir: None,
        no_update_check: false,
        update_source: None,
        update_now: false,
        render_distance: None,
        no_vsync: false,
        enhanced_graphics: None,
        sun_shadows: None,
        reflections: None,
        edge_smoothing: None,
        graphics_effects: None,
        render_scale: None,
        weather_opacity: None,
        queue_notifications: None,
        improved_fog: None,
        new_world: false,
        bench: false,
        bench_tick: None,
        bench_seconds: 60.0,
        bench_warmup: 10.0,
        bench_entity_cull: Default::default(),
        screenshot: None,
        camera: Default::default(),
        ride: None,
        bench_render: false,
        benchmark_scene: None,
        benchmark_output: None,
        benchmark_duration: 60.0,
        benchmark_warmup: 10.0,
        benchmark_offscreen: false,
        benchmark_frame_latency: voxelcraft::performance::DEFAULT_FRAME_LATENCY,
        benchmark_window_mode: "windowed",
        benchmark_gpu_timestamps: true,
        physical_size: None,
        debug_overlay: false,
        mode: None,
        open_inventory: false,
        open_trading: false,
        open_book: false,
        left_handed: None,
        skin: None,
        skin_model: None,
        resource_packs: Vec::new(),
        lang: None,
        pad_player: None,
        pad_dimension: None,
        inventory_search: None,
        open_menu: None,
        advancements: Vec::new(),
        advancement_view: None,
        toasts: Vec::new(),
        time: None,
        weather: None,
        thunder: false,
        gui_scale: None,
        open_recipe_book: false,
        recipe_alternatives: None,
        creative_tab: None,
        hardcore: false,
        gamerules: Vec::new(),
        dimension: None,
        place: Vec::new(),
        commands: Vec::new(),
        press: Vec::new(),
        signs: Vec::new(),
        pots: Vec::new(),
        open_block: None,
        carts: Vec::new(),
        decor: Vec::new(),
        brush: Vec::new(),
        projectiles: Vec::new(),
        spawn: Vec::new(),
        spawn_held: Vec::new(),
        spawn_baby: Vec::new(),
        spawn_captain: Vec::new(),
        spawn_effects: Vec::new(),
        spawn_trial: Vec::new(),
        spawn_villager: Vec::new(),
        wait: 0.0,
        animation_time: None,
        spawn_dragon: Vec::new(),
        still_mobs: false,
        turn: None,
        gateway_age: None,
        burning: false,
        show: Vec::new(),
        panorama: None,
        item_review: None,
        item_review_range: Vec::new(),
        world_icon: false,
        pose: None,
        health: None,
        air: None,
        food: None,
        xp: None,
        stats: None,
        effects: Vec::new(),
        orbs: Vec::new(),
        give: Vec::new(),
        wear: Vec::new(),
        offhand: None,
        enchants: Vec::new(),
        dyes: Vec::new(),
        drop: Vec::new(),
        mute: false,
        no_hud: false,
        volume: None,
        export_sounds: false,
        export_music: false,
    };
    let mut it = arguments.into_iter().peekable();
    while let Some(a) = it.next() {
        let mut value = |name: &str| it.next().ok_or(format!("{name} needs a value"));
        match a.as_str() {
            // The folder is optional: an option after `--server` isn't one.
            "--server" => {
                let dir = it.next_if(|v| !v.starts_with("--")).unwrap_or_else(|| ".".into());
                args.server = Some(dir.into());
            }
            "--port" => args.server_port = Some(value("--port")?.parse().map_err(|_| "bad --port number")?),
            "--safeMode" => args.safe_mode = true,
            "--allow-missing-mods" => args.allow_missing_mods = true,
            "--mods-dir" => args.mods_dir = Some(value("--mods-dir")?.into()),
            "--no-mods" => args.no_mods = true,
            "--host-lan" => args.host_lan = Some(value("--host-lan")?.parse().map_err(|_| "bad --host-lan IP:PORT")?),
            "--join" => args.join = Some(value("--join")?),
            "--profile" => {
                let profile = value("--profile")?;
                if !voxelcraft::control::valid_name(&profile) {
                    return Err("invalid --profile (1..24 letters, digits, underscores)".into());
                }
                args.profile = Some(profile);
            }
            "--agent-listen" => {
                args.agent_listen = Some(value("--agent-listen")?.parse().map_err(|_| "bad --agent-listen IP:PORT")?)
            }
            "--agent-token" => args.agent_token = Some(value("--agent-token")?),
            "--agent-cheats" => args.agent_cheats = true,
            "--lan-cheats" => args.lan_cheats = true,
            "--allow-commands" => args.allow_commands = true,
            "--lan-pvp" => args.lan_pvp = true,
            "--split-screen" => {
                let v = value("--split-screen")?;
                args.split_screen = v.split(',').map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect();
                if args.split_screen.len() > 3 || !args.split_screen.iter().all(|n| voxelcraft::control::valid_name(n))
                {
                    return Err(format!("--split-screen needs up to 3 player names (got {v})"));
                }
            }
            "--split-layout" => {
                args.split_side = match value("--split-layout")?.as_str() {
                    "side" => true,
                    "stacked" => false,
                    _ => return Err("--split-layout needs stacked or side".into()),
                }
            }
            "--open-console" => args.open_console = true,
            "--seed" => args.seed = Some(value("--seed")?.parse().map_err(|_| "bad seed")?),
            "--world-type" => {
                args.world_type = Some(
                    app::world_options::parse_type(&value("--world-type")?)
                        .map_err(|e| format!("--world-type: {e}"))?,
                );
            }
            "--no-structures" => args.no_structures = true,
            "--bonusChest" => args.bonus_chest = true,
            "--world" => args.world = Some(value("--world")?),
            "--data-dir" => args.data_dir = Some(value("--data-dir")?.into()),
            "--no-update-check" => args.no_update_check = true,
            "--update-source" => args.update_source = Some(value("--update-source")?.into()),
            "--update-now" => args.update_now = true,
            "--rd" => args.render_distance = Some(value("--rd")?.parse::<i32>().map_err(|_| "bad --rd")?.clamp(2, 32)),
            "--no-vsync" => args.no_vsync = true,
            "--improved-fog" | "--queue-notices" | "--edge-smoothing" => {
                let option = match a.as_str() {
                    "--improved-fog" => &mut args.improved_fog,
                    "--edge-smoothing" => &mut args.edge_smoothing,
                    _ => &mut args.queue_notifications,
                };
                *option = Some(match value(&a)?.as_str() {
                    "on" => true,
                    "off" => false,
                    _ => return Err(format!("{a}: expected on or off")),
                });
            }
            "--sun-shadows" => {
                args.sun_shadows = Some(
                    render::Quality::parse(&value("--sun-shadows")?)
                        .ok_or("--sun-shadows: expected off, medium or high")?,
                );
            }
            "--weather-opacity" => {
                args.weather_opacity = Some(
                    value("--weather-opacity")?
                        .parse::<u8>()
                        .ok()
                        .filter(|v| (25..=100).contains(v))
                        .ok_or("--weather-opacity: expected 25 to 100")?,
                );
            }
            "--reflections" => {
                args.reflections = Some(
                    render::Quality::parse(&value("--reflections")?)
                        .ok_or("--reflections: expected off, medium or high")?,
                );
            }
            "--graphics-effects" => {
                args.graphics_effects = Some(render::Effects::parse(&value("--graphics-effects")?)?);
            }
            "--render-scale" => {
                let (lo, hi) = app::RENDER_SCALE;
                args.render_scale = Some(
                    value("--render-scale")?
                        .parse::<u8>()
                        .ok()
                        .filter(|v| (lo..=hi).contains(v) && v % app::RENDER_SCALE_STEP == 0)
                        .ok_or("--render-scale: expected 50 to 100 in steps of 5")?,
                );
            }
            "--graphics" => {
                args.enhanced_graphics = Some(match value("--graphics")?.as_str() {
                    "enhanced" => true,
                    "classic" => false,
                    _ => return Err("--graphics: expected enhanced or classic".into()),
                });
            }
            "--new" => args.new_world = true,
            "--bench" => args.bench = true,
            "--bench-tick" => args.bench_tick = Some(value("--bench-tick")?),
            "--bench-seconds" => {
                args.bench_seconds = finite_seconds(&value("--bench-seconds")?).ok_or("bad --bench-seconds")?
            }
            "--bench-warmup" => {
                args.bench_warmup = finite_seconds(&value("--bench-warmup")?).ok_or("bad --bench-warmup")?
            }
            "--bench-entity-cull" => {
                args.bench_entity_cull = voxelcraft::tick_bench::EntityCull::parse(&value("--bench-entity-cull")?)
                    .ok_or("bad --bench-entity-cull (java or fog)")?
            }
            "--bench-render" => args.bench_render = true,
            "--benchmark-scene" => {
                args.benchmark_scene = Some(voxelcraft::performance::parse_scene(&value("--benchmark-scene")?)?);
            }
            "--benchmark-output" => args.benchmark_output = Some(value("--benchmark-output")?.into()),
            "--benchmark-duration" => {
                args.benchmark_duration = voxelcraft::performance::parse_duration(&value("--benchmark-duration")?)?;
            }
            "--benchmark-warmup" => {
                args.benchmark_warmup = voxelcraft::performance::parse_warmup(&value("--benchmark-warmup")?)?;
            }
            "--benchmark-offscreen" => args.benchmark_offscreen = true,
            "--benchmark-frame-latency" => {
                args.benchmark_frame_latency =
                    voxelcraft::performance::parse_frame_latency(&value("--benchmark-frame-latency")?)?;
            }
            "--benchmark-window-mode" => {
                args.benchmark_window_mode =
                    voxelcraft::performance::parse_window_mode(&value("--benchmark-window-mode")?)?;
            }
            "--benchmark-no-gpu-timestamps" => args.benchmark_gpu_timestamps = false,
            "--size" => {
                let value = value("--size")?;
                let (w, h) = value.split_once('x').ok_or("--size requires WIDTHxHEIGHT in physical pixels")?;
                let parse = |v: &str| {
                    v.parse::<u32>()
                        .ok()
                        .filter(|&n| (320..=8192).contains(&n))
                        .ok_or("physical size must be 320..8192 pixels")
                };
                args.physical_size = Some((parse(w)?, parse(h)?));
            }
            "--f3" => args.debug_overlay = true,
            "--inventory-search" => args.inventory_search = Some(value("--inventory-search")?),
            "--open-inventory" => args.open_inventory = true,
            "--cursor" => {
                let value = value("--cursor")?;
                let (x, y) = value.split_once(',').ok_or("--cursor requires X,Y in window pixels")?;
                let parse = |v: &str| v.trim().parse::<f32>().ok().filter(|n| n.is_finite() && *n >= 0.0);
                args.cursor = Some((parse(x).ok_or("bad --cursor x")?, parse(y).ok_or("bad --cursor y")?));
            }
            "--open-trading" => args.open_trading = true,
            "--open-book" => args.open_book = true,
            "--main-hand" => {
                args.left_handed = Some(match value("--main-hand")?.as_str() {
                    "left" => true,
                    "right" => false,
                    other => return Err(format!("--main-hand: expected left or right, got {other}")),
                })
            }
            "--skin" => args.skin = Some(value("--skin")?.into()),
            "--resource-pack" => args.resource_packs.push(value("--resource-pack")?.into()),
            "--lang" => args.lang = Some(value("--lang")?),
            "--skin-model" => {
                let m = value("--skin-model")?;
                args.skin_model = Some(
                    voxelcraft::entity::player_skin::ArmModel::from_id(&m)
                        .ok_or_else(|| format!("--skin-model: expected wide or slim, got {m}"))?,
                );
            }
            "--pad-player" => {
                let m = value("--pad-player")?;
                const SCREENS: [&str; 7] =
                    ["play", "pause", "inventory", "crafting", "palette", "advancements", "statistics"];
                if !SCREENS.contains(&m.as_str()) {
                    return Err(format!("--pad-player: expected one of {}, got {m}", SCREENS.join(", ")));
                }
                args.pad_player = Some(m);
            }
            "--open-menu" => {
                let m = value("--open-menu")?;
                const MENUS: [&str; 35] = [
                    "pause",
                    "statistics",
                    "statistics_items",
                    "statistics_mobs",
                    "options",
                    "skin",
                    "video",
                    "sound",
                    "controls",
                    "mouse",
                    "keybinds",
                    "accessibility",
                    "chat",
                    "language",
                    "resourcepacks",
                    "mods",
                    "mod",
                    "world",
                    "lan",
                    "title",
                    "select",
                    "create",
                    "create-world",
                    "create-more",
                    "create-flat",
                    "create-flat-presets",
                    "create-biome",
                    "edit",
                    "recreate",
                    "backup",
                    "missing-mods",
                    "pack-error",
                    "multiplayer",
                    "direct",
                    "mods-differ",
                ];
                if !MENUS.contains(&m.as_str()) {
                    return Err(format!("--open-menu: expected one of {}, got {m}", MENUS.join(", ")));
                }
                args.open_menu = Some(m);
            }
            "--advancement" => {
                let v = value("--advancement")?;
                for entry in v.split_whitespace() {
                    let (key, n) = match entry.split_once(',') {
                        Some((key, n)) => (key, n.parse().ok()),
                        None => (entry, Some(usize::MAX)),
                    };
                    let id = voxelcraft::advancement::by_key(key);
                    args.advancements.push(id.zip(n).ok_or(format!("--advancement needs id[,n] (got {entry})"))?);
                }
            }
            "--advancement-view" => args.advancement_view = Some(value("--advancement-view")?),
            "--toast" => {
                let v = value("--toast")?;
                args.toasts.push(voxelcraft::advancement::by_key(&v).ok_or(format!("--toast: no advancement {v}"))?);
            }
            "--creative" => args.mode = Some(app::GameMode::Creative),
            "--survival" => args.mode = Some(app::GameMode::Survival),
            "--open-block" => {
                let v = value("--open-block")?;
                let n: Vec<i32> = v
                    .split(',')
                    .map(|s| s.trim().parse().map_err(|_| format!("--open-block needs x,y,z (got {v})")))
                    .collect::<Result<_, _>>()?;
                let &[x, y, z] = &n[..] else { return Err(format!("--open-block needs x,y,z (got {v})")) };
                args.open_block = Some(glam::IVec3::new(x, y, z));
            }
            "--command" => args.commands.push(value("--command")?),
            "--press" => {
                let v = value("--press")?;
                let chord = app::scripted_keys::Chord::parse(&v).ok_or(format!("--press: no such keys: {v}"))?;
                args.press.push(chord);
            }
            "--place" => {
                let v = value("--place")?;
                let parts: Vec<&str> = v.split(',').collect();
                let bad = || format!("--place needs x,y,z,block (got {v})");
                if parts.len() != 4 {
                    return Err(bad());
                }
                // `~` for y means "on the terrain surface".
                let n: Vec<i32> = parts[..3]
                    .iter()
                    .map(|s| if s.trim() == "~" { Ok(i32::MIN) } else { s.trim().parse().map_err(|_| bad()) })
                    .collect::<Result<_, _>>()?;
                // A block name, or a raw id for oriented states (stairs facing east...).
                let name = parts[3].trim();
                let block = (name
                    .parse::<u16>()
                    .ok()
                    .filter(|&id| (id as usize) < world::block::STATE_CAPACITY)
                    .map(world::block::Block))
                .filter(|b| *b == world::block::Block::AIR || b.kind() != world::block::RenderKind::Invisible)
                .or_else(|| world::block::Block::from_name(name))
                .ok_or_else(bad)?;
                args.place.push((glam::IVec3::new(n[0], n[1], n[2]), block));
            }
            "--pot" => {
                let v = value("--pot")?;
                let parts: Vec<&str> = v.splitn(4, ',').collect();
                let bad = || format!("--pot needs x,y,z,back|left|right|front (got {v})");
                if parts.len() != 4 {
                    return Err(bad());
                }
                let n: Vec<i32> =
                    parts[..3].iter().map(|s| s.trim().parse().map_err(|_| bad())).collect::<Result<_, _>>()?;
                let mut sides = [None; 4];
                for (side, name) in sides.iter_mut().zip(parts[3].split('|')) {
                    let name = name.trim().replace('_', " ");
                    if !name.is_empty() {
                        *side = Some(item::Item::from_name(&name).ok_or(format!("--pot: unknown item {name}"))?);
                    }
                }
                args.pots.push((glam::IVec3::new(n[0], n[1], n[2]), sides));
            }
            "--sign" => {
                let v = value("--sign")?;
                let parts: Vec<&str> = v.splitn(4, ',').collect();
                let bad = || format!("--sign needs x,y,z,line1|line2|line3|line4 (got {v})");
                if parts.len() != 4 {
                    return Err(bad());
                }
                let n: Vec<i32> =
                    parts[..3].iter().map(|s| s.trim().parse().map_err(|_| bad())).collect::<Result<_, _>>()?;
                let mut lines: [String; 4] = Default::default();
                for (line, text) in lines.iter_mut().zip(parts[3].split('|')) {
                    *line = text.to_string();
                }
                args.signs.push((glam::IVec3::new(n[0], n[1], n[2]), lines));
            }
            "--ride" => args.ride = Some(value("--ride")?.replace('_', " ")),
            "--decor" => {
                let v = value("--decor")?;
                let parts: Vec<&str> = v.split(',').map(str::trim).collect();
                let bad = || format!("--decor needs x,y,z,face,item[,held] (got {v})");
                if !(5..=6).contains(&parts.len()) {
                    return Err(bad());
                }
                let n: Vec<i32> = parts[..3].iter().map(|s| s.parse().map_err(|_| bad())).collect::<Result<_, _>>()?;
                let face = match parts[3] {
                    "up" => glam::IVec3::Y,
                    "down" => glam::IVec3::NEG_Y,
                    "north" => glam::IVec3::NEG_Z,
                    "south" => glam::IVec3::Z,
                    "east" => glam::IVec3::X,
                    "west" => glam::IVec3::NEG_X,
                    _ => return Err(bad()),
                };
                let item = item::Item::from_name(parts[4]).ok_or_else(bad)?;
                let held = parts.get(5).map(|h| item::Item::from_name(h).ok_or_else(bad)).transpose()?;
                args.decor.push((glam::IVec3::new(n[0], n[1], n[2]), face, item, held));
            }
            "--brush" => {
                let v = value("--brush")?;
                let parts: Vec<&str> = v.split(',').map(str::trim).collect();
                let bad = || format!("--brush needs x,y,z,face,strokes (got {v})");
                if parts.len() != 5 {
                    return Err(bad());
                }
                let n: Vec<i32> = parts[..3].iter().map(|s| s.parse().map_err(|_| bad())).collect::<Result<_, _>>()?;
                let face = match parts[3] {
                    "up" => glam::IVec3::Y,
                    "down" => glam::IVec3::NEG_Y,
                    "north" => glam::IVec3::NEG_Z,
                    "south" => glam::IVec3::Z,
                    "east" => glam::IVec3::X,
                    "west" => glam::IVec3::NEG_X,
                    _ => return Err(bad()),
                };
                let strokes = parts[4].parse().ok().filter(|s| (1..=9).contains(s)).ok_or_else(bad)?;
                args.brush.push((glam::IVec3::new(n[0], n[1], n[2]), face, strokes));
            }
            "--projectile" => {
                let v = value("--projectile")?;
                let parts: Vec<_> = v.split(',').collect();
                let bad = || format!("--projectile needs arrow|trident,x,y,z[,fire] (got {v})");
                if !(4..=5).contains(&parts.len()) || parts.get(4).is_some_and(|&f| f != "fire") {
                    return Err(bad());
                }
                let trident = match parts[0] {
                    "arrow" => false,
                    "trident" => true,
                    _ => return Err(bad()),
                };
                let n: Vec<i32> = parts[1..4].iter().map(|s| s.parse()).collect::<Result<_, _>>().map_err(|_| bad())?;
                args.projectiles.push((trident, glam::IVec3::new(n[0], n[1], n[2]), parts.len() == 5));
            }
            "--cart" => {
                let v = value("--cart")?;
                let parts: Vec<_> = v.split(',').collect();
                if parts.len() != 4 {
                    return Err(
                        "--cart needs x,y,z,rideable|chest|hopper|tnt|furnace|furnace_lit|<boat or cushion item>"
                            .into(),
                    );
                }
                let n: Vec<i32> = parts[..3]
                    .iter()
                    .map(|s| s.parse())
                    .collect::<Result<_, _>>()
                    .map_err(|_| "--cart coordinates must be integers")?;
                let kind = match parts[3] {
                    "rideable" => entity::minecart::CartKind::Rideable,
                    "chest" => entity::minecart::CartKind::Chest,
                    "hopper" => entity::minecart::CartKind::Hopper,
                    "tnt" => entity::minecart::CartKind::Tnt,
                    // v0.17 Track D1: `furnace_lit` places it with an item's fuel.
                    "furnace" | "furnace_lit" => entity::minecart::CartKind::Furnace,
                    name => voxelcraft::java_registry::item(name, "")
                        .or_else(|| item::Item::from_name(name))
                        .and_then(entity::minecart::CartKind::from_item)
                        .ok_or("unknown vehicle kind")?,
                };
                args.carts.push((kind, glam::IVec3::new(n[0], n[1], n[2]), parts[3] == "furnace_lit"));
            }
            "--spawn" => {
                let v = value("--spawn")?;
                let parts: Vec<&str> = v.split(',').map(str::trim).collect();
                let bad = || format!("--spawn needs kind,x,y,z (got {v})");
                // `kind,x,y,z,baby,material,glint` is the one seven-part form.
                if !(4..=6).contains(&parts.len()) && !(parts.len() == 7 && parts[4] == "baby") {
                    return Err(bad());
                }
                let kind = entity::MobKind::from_name(parts[0]).ok_or_else(bad)?;
                let n: Vec<i32> = parts[1..4]
                    .iter()
                    .map(|s| if *s == "~" { Ok(i32::MIN) } else { s.parse().map_err(|_| bad()) })
                    .collect::<Result<_, _>>()?;
                const TYPES: [&str; 7] = ["desert", "jungle", "plains", "savanna", "snow", "swamp", "taiga"];
                let dressed = |p: &str| TYPES.contains(&p.split(':').next().unwrap_or(""));
                let villager = matches!(kind, entity::MobKind::Villager | entity::MobKind::ZombieVillager);
                // v1.5 Track 1: `wolf,x,y,z[,baby],variant[:tame|:angry]`, a
                // wolf's coat and mood for the capture scenes.
                let wolf_coat = |p: &str| {
                    let (name, mood) = p.split_once(':').unwrap_or((p, ""));
                    kind == entity::MobKind::Wolf
                        && voxelcraft::content::wolf_variant::WolfVariant::from_name(name).is_some()
                        && matches!(mood, "" | "tame" | "angry")
                };
                // v1.12 Track 4: `kind,x,y,z[,baby],look`, a horse's,
                // donkey's, mule's, undead horse's or llama's coat,
                // markings, saddle, chest, armor or carpet.
                let mount_look = |p: &str| entity::mounts::Look::parse(kind, p).is_some();
                // v1.14 Track 11: `kind,x,y,z,look`, a monster's or boss's
                // turn, size, colour or state.
                let monster_look = |p: &str| entity::Mob::new(kind, glam::DVec3::ZERO, 0.0).pose_monster_for_capture(p);
                // v1.14 Track 13: `kind,x,y,z[,baby],look`, a fish's,
                // axolotl's, glow squid's or turtle's.
                let water_look = |p: &str| {
                    let mut m = entity::Mob::new(kind, glam::DVec3::ZERO, 0.0);
                    entity::aquatic::variant::dress(&mut m, p)
                };
                // v1.14 Track 12: a textured land or air mob's variant and
                // state (`panda,x,y,z,brown:eating`).
                let mount_look = |p: &str| mount_look(p) || entity::land_air_look::valid(kind, p) || water_look(p);
                let armor = if villager && parts[4..].iter().any(|p| dressed(p)) {
                    // v1.0 gap Track 7e: a villager's type (with `baby`, a
                    // zombie villager's armor material or a held item).
                    let mut armor = None;
                    for &p in &parts[4..] {
                        if dressed(p) {
                            args.spawn_villager.push((args.spawn.len(), p.to_owned()));
                        } else if p == "baby" {
                            args.spawn_baby.push(args.spawn.len());
                        } else if let Some(material) = entity::armor::ArmorKind::from_name(p) {
                            armor = Some(entity::armor::Equipped { kind: material, glint: false });
                        } else {
                            let held = item::Item::from_name(p).ok_or_else(|| format!("--spawn: unknown item {p}"))?;
                            args.spawn_held.push((args.spawn.len(), held));
                        }
                    }
                    armor
                } else if parts.len() == 5 && parts[4] != "captain" && entity::capture_look::is_look(kind, parts[4]) {
                    // v1.14 Track 10: `kind,x,y,z,look[:look]`, a golem's
                    // cracks, a witch drinking, a ravager's roar and the
                    // like, or any mob from its `side` or `back`.
                    args.spawn_villager.push((args.spawn.len(), parts[4].to_owned()));
                    None
                } else if parts.len() == 5 && parts[4] == "captain" {
                    // R13b: a raid or patrol captain (`--spawn pillager,x,y,z,captain`).
                    args.spawn_captain.push(args.spawn.len());
                    None
                } else if parts.len() >= 5 && parts[4] == "baby" {
                    // v1.0 gap Track 7f: `kind,x,y,z,baby,item`, a baby
                    // holding an item (a fox kit's mouth item); v1.0 second
                    // gap round R6c: `kind,x,y,z,baby,material[,glint]`, a
                    // baby zombie or piglin in armor.
                    args.spawn_baby.push(args.spawn.len());
                    let wears =
                        kind.is_zombie() || matches!(kind, entity::MobKind::Piglin | entity::MobKind::ZombifiedPiglin);
                    match parts.get(5) {
                        Some(p) if parts.len() == 6 && (wolf_coat(p) || mount_look(p)) => {
                            args.spawn_villager.push((args.spawn.len(), (*p).to_owned()));
                            None
                        }
                        Some(p) if wears && entity::armor::ArmorKind::from_name(p).is_some() => {
                            let material = entity::armor::ArmorKind::from_name(p).expect("checked");
                            Some(entity::armor::Equipped { kind: material, glint: parts.get(6) == Some(&"glint") })
                        }
                        Some(p) => {
                            let held = item::Item::from_name(p).ok_or_else(|| format!("--spawn: unknown item {p}"))?;
                            args.spawn_held.push((args.spawn.len(), held));
                            None
                        }
                        None => None,
                    }
                } else if parts.len() == 5 && kind == entity::MobKind::Parrot && parts[4] == "shoulder" {
                    // R11f: `parrot,x,y,z,shoulder`, a parrot on the host's
                    // shoulder (in their shoulder data), for the capture
                    // scenes.
                    args.spawn_villager.push((args.spawn.len(), parts[4].to_owned()));
                    None
                } else if parts.len() == 5
                    && kind == entity::MobKind::Rabbit
                    && matches!(
                        parts[4],
                        "brown" | "white" | "black" | "white_splotched" | "gold" | "salt" | "evil" | "toast"
                    )
                {
                    // v1.1 Track 4: `rabbit,x,y,z,variant` (Java's variant
                    // names, `evil` the killer bunny) or `toast` (a rabbit
                    // named Toast), for the capture scenes.
                    args.spawn_villager.push((args.spawn.len(), parts[4].to_owned()));
                    None
                } else if parts.len() == 5 && kind == entity::MobKind::Cat && matches!(parts[4], "sitting" | "lying") {
                    // R11c: `kind,x,y,z,sitting|lying`, a tame cat in its
                    // sitting or lying pose, for the capture scenes.
                    args.spawn_villager.push((args.spawn.len(), parts[4].to_owned()));
                    None
                } else if parts.len() == 5 && parts[4] == "spawner" {
                    // v1.14 Track 11: `kind,x,y,z,spawner`, a trial spawner
                    // showing the mob, in its place.
                    args.spawn_villager.push((args.spawn.len(), parts[4].to_owned()));
                    None
                } else if parts.len() == 5 && (wolf_coat(parts[4]) || mount_look(parts[4]) || monster_look(parts[4])) {
                    args.spawn_villager.push((args.spawn.len(), parts[4].to_owned()));
                    None
                } else if parts.len() == 5
                    && voxelcraft::content::farm_variant::FarmVariant::from_name(parts[4]).is_some()
                {
                    // R11b: `kind,x,y,z,cold|warm|temperate`, a chicken's,
                    // cow's or pig's climate variant, for the capture scenes.
                    args.spawn_villager.push((args.spawn.len(), parts[4].to_owned()));
                    None
                } else if parts.len() == 5
                    && (kind == entity::MobKind::Allay || entity::armor::ArmorKind::from_name(parts[4]).is_none())
                {
                    let held =
                        item::Item::from_name(parts[4]).ok_or_else(|| format!("--spawn: unknown item {}", parts[4]))?;
                    args.spawn_held.push((args.spawn.len(), held));
                    None
                } else if parts.len() >= 5 {
                    if !(kind.is_zombie() || kind == entity::MobKind::Skeleton) {
                        return Err("--spawn armor is only for zombies and skeletons".into());
                    }
                    let material = entity::armor::ArmorKind::from_name(parts[4])
                        .ok_or_else(|| format!("--spawn: unknown armor {}", parts[4]))?;
                    let glint = if parts.len() == 6 {
                        if parts[5] != "glint" {
                            return Err("--spawn: expected glint after the armor material".into());
                        }
                        true
                    } else {
                        false
                    };
                    Some(entity::armor::Equipped { kind: material, glint })
                } else {
                    None
                };
                args.spawn.push((kind, glam::IVec3::new(n[0], n[1], n[2]), armor));
            }
            "--wait" => args.wait = value("--wait")?.parse().map_err(|_| "bad --wait")?,
            "--spawn-dragon" => {
                let v = value("--spawn-dragon")?;
                let bad = || format!("--spawn-dragon needs x,y,z,yaw[,death ticks] (got {v})");
                let n: Vec<f64> =
                    v.split(',').map(|s| s.trim().parse()).collect::<Result<_, _>>().map_err(|_| bad())?;
                let ([x, y, z, yaw] | [x, y, z, yaw, _]) = n[..] else { return Err(bad()) };
                args.spawn_dragon.push((glam::DVec3::new(x, y, z), yaw as f32, n.get(4).map_or(0, |&t| t as u32)));
            }
            "--still-mobs" => args.still_mobs = true,
            "--turn" => {
                let rate = value("--turn")?.parse::<f32>().ok().filter(|r| r.is_finite());
                args.turn = Some(rate.ok_or("bad --turn")?);
            }
            "--spawn-effect" => {
                let last = args.spawn.len().checked_sub(1).ok_or("--spawn-effect follows a --spawn")?;
                let active = voxelcraft::simulation::effects::Active::parse_option(&value("--spawn-effect")?)?;
                args.spawn_effects.push((last, active));
            }
            "--spawn-trial" => {
                let last = args.spawn.len().checked_sub(1).ok_or("--spawn-trial follows a --spawn")?;
                let v = value("--spawn-trial")?;
                let kind = entity::armor::ArmorKind::from_name(&v)
                    .filter(|k| {
                        matches!(
                            k,
                            entity::armor::ArmorKind::Chain
                                | entity::armor::ArmorKind::Iron
                                | entity::armor::ArmorKind::Diamond
                        )
                    })
                    .ok_or(format!("--spawn-trial needs chainmail, iron or diamond (got {v})"))?;
                args.spawn_trial.push((last, kind));
            }
            "--gateway-age" => {
                args.gateway_age = Some(value("--gateway-age")?.parse().map_err(|_| "bad --gateway-age")?)
            }
            "--burning" => args.burning = true,
            "--show" => args.show.push(app::Show::parse(&value("--show")?)?),
            "--animation-time" => {
                args.animation_time = Some(value("--animation-time")?.parse().map_err(|_| "bad --animation-time")?);
            }
            "--time" => args.time = Some(value("--time")?.parse::<f64>().map_err(|_| "bad --time")?.rem_euclid(1.0)),
            "--weather" => {
                let weather = voxelcraft::capture::parse_weather(&value("--weather")?)?;
                args.weather = Some(weather != voxelcraft::capture::Weather::Clear);
                args.thunder = weather == voxelcraft::capture::Weather::Thunder;
            }
            "--gui-scale" => args.gui_scale = Some(voxelcraft::capture::parse_gui_scale(&value("--gui-scale")?)?),
            "--open-recipe-book" => args.open_recipe_book = true,
            "--recipe-alternatives" => {
                let v = value("--recipe-alternatives")?;
                item::Item::from_name(v.trim()).ok_or(format!("--recipe-alternatives: unknown item {v}"))?;
                args.open_recipe_book = true;
                args.recipe_alternatives = Some(v.trim().to_string());
            }
            "--creative-tab" => {
                args.creative_tab = Some(voxelcraft::capture::parse_creative_tab(&value("--creative-tab")?)?);
            }
            "--hardcore" => args.hardcore = true,
            "--gamerule" => args.gamerules.push(voxelcraft::capture::parse_gamerule(&value("--gamerule")?)?),
            "--dimension" | "--pad-dimension" => {
                let v = value(&a)?;
                if !world::terrain::Dimension::BUILTINS.iter().any(|d| d.name() == v)
                    && (v.len() > world::custom_dimension::MAX_ID || !world::storage::valid_custom_dimension_id(&v))
                {
                    return Err(format!("{a}: expected overworld, nether, end or namespace:path, got {v}"));
                }
                if a == "--dimension" {
                    args.dimension = Some(v);
                } else {
                    args.pad_dimension = Some(v);
                }
            }
            "--health" => args.health = Some(value("--health")?.parse().map_err(|_| "bad --health")?),
            "--air" => args.air = Some(value("--air")?.parse().map_err(|_| "bad --air")?),
            "--food" => args.food = Some(value("--food")?.parse().map_err(|_| "bad --food")?),
            "--stats" => args.stats = Some(value("--stats")?),
            "--xp" => args.xp = Some(value("--xp")?.parse().map_err(|_| "bad --xp")?),
            "--effect" => {
                args.effects.push(voxelcraft::simulation::effects::Active::parse_option(&value("--effect")?)?)
            }
            "--orbs" => args.orbs.push(value("--orbs")?.parse().map_err(|_| "bad --orbs")?),
            flag @ ("--give" | "--drop") => {
                let v = value(flag)?;
                let (name, count) = v.split_once(',').unwrap_or((&v, "1"));
                let item = item::Item::from_name(name.trim()).ok_or(format!("{flag}: unknown item {name}"))?;
                let count = count.trim().parse().map_err(|_| format!("{flag}: bad count in {v}"))?;
                if flag == "--give" { &mut args.give } else { &mut args.drop }.push((item, count));
            }
            "--enchant" => {
                let v = value("--enchant")?;
                let (name, level) = v.split_once(',').unwrap_or((&v, "1"));
                let e = enchant::Enchantment::from_name(name.trim()).ok_or(format!("--enchant: unknown {name}"))?;
                args.enchants.push((e, level.trim().parse().map_err(|_| format!("--enchant: bad level in {v}"))?));
            }
            "--dye" => {
                let v = value("--dye")?;
                for name in v.split(',') {
                    let name = name.trim().replace('_', " ");
                    let colour = voxelcraft::color::DyeColor::ALL
                        .into_iter()
                        .find(|c| c.adjective() == name)
                        .ok_or(format!("--dye: unknown colour {name}"))?;
                    args.dyes.push(colour);
                }
            }
            "--offhand" => {
                let v = value("--offhand")?;
                args.offhand = Some(item::Item::from_name(v.trim()).ok_or(format!("--offhand: unknown item {v}"))?);
            }
            "--wear" => {
                let v = value("--wear")?;
                // v1.1 Track 5: heads and skulls too (the head slot).
                let item = item::Item::from_name(v.trim())
                    .filter(|&i| i.as_armor().is_some() || world::skulls::kind_of_item(i).is_some());
                args.wear.push(item.ok_or(format!("--wear: not armor or a head: {v}"))?);
            }
            "--camera" => {
                args.camera = match value("--camera")?.as_str() {
                    "first" => voxelcraft::camera::CameraMode::First,
                    "third" => voxelcraft::camera::CameraMode::Third,
                    "front" => voxelcraft::camera::CameraMode::Front,
                    _ => return Err("--camera must be first, third or front".into()),
                }
            }
            "--screenshot" => args.screenshot = Some(value("--screenshot")?),
            "--panorama" => args.panorama = Some(value("--panorama")?.into()),
            "--item-review" => args.item_review = Some(value("--item-review")?.into()),
            "--item-review-range" => {
                let v = value("--item-review-range")?;
                let bad = || format!("--item-review-range needs N or FROM-TO, comma-separated (got {v})");
                for part in v.split(',') {
                    let (a, b) = part.split_once('-').unwrap_or((part, part));
                    let (a, b) = (a.trim().parse().map_err(|_| bad())?, b.trim().parse().map_err(|_| bad())?);
                    if a > b {
                        return Err(bad());
                    }
                    args.item_review_range.push((a, b));
                }
            }
            "--world-icon" => args.world_icon = true,
            "--pose" => {
                let v: Vec<f64> = value("--pose")?.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                args.pose = Some(v.try_into().map_err(|_| "--pose needs x,y,z,yaw,pitch")?);
            }
            "--mute" => args.mute = true,
            "--no-hud" => args.no_hud = true,
            "--volume" => {
                args.volume = Some(value("--volume")?.parse::<f32>().map_err(|_| "bad --volume")?.clamp(0.0, 1.0))
            }
            "--export-music" => args.export_music = true,
            "--export-sounds" => args.export_sounds = true,
            "-h" | "--help" => return Err(usage()),
            other => return Err(format!("unknown argument {other}\n\n{}", usage())),
        }
    }
    if let Some(world) = &args.world {
        data::validate_world_name(world)?;
    }
    if args.pad_dimension.is_some() && (args.pad_player.is_none() || args.screenshot.is_none()) {
        return Err("--pad-dimension needs --pad-player and --screenshot".into());
    }
    // A creative tab is a creative inventory screen; the recipe book opens
    // in the inventory unless a block's screen (a crafting table) is asked for.
    if args.creative_tab.is_some() {
        if args.mode.is_some_and(|mode| mode != app::GameMode::Creative) {
            return Err("--creative-tab needs creative mode".into());
        }
        args.mode = Some(app::GameMode::Creative);
        args.open_inventory = true;
    }
    // A normal run's GUI Scale is the saved option, and an override would be
    // written back when the options are next saved: the flag is for scripted
    // runs, which read and save no options file.
    if args.gui_scale.is_some() && args.screenshot.is_none() && !args.bench_render && args.benchmark_scene.is_none() {
        return Err("--gui-scale is for scripted runs (--screenshot, --bench-render, --benchmark-scene)".into());
    }
    if args.open_recipe_book && args.open_block.is_none() {
        args.open_inventory = true;
    }
    // The Nether benchmark scene starts there, arriving through a portal.
    if args.benchmark_scene.as_deref() == Some("nether") {
        args.dimension = Some("nether".to_owned());
    }
    Ok(args)
}

impl Args {
    /// Forgets the options that set up one world (`--give`, `--pose`, ...)
    /// once it has loaded, so worlds picked later start as saved.
    pub fn clear_one_shot(&mut self) {
        self.new_world = false;
        self.host_lan = None;
        self.join = None;
        self.seed = None;
        self.world_type = None;
        self.no_structures = false;
        self.bonus_chest = false;
        self.mode = None;
        self.open_inventory = false;
        self.cursor = None;
        self.open_trading = false;
        self.open_book = false;
        self.pad_player = None;
        self.pad_dimension = None;
        self.inventory_search = None;
        self.open_console = false;
        self.open_menu = None;
        self.advancements.clear();
        self.advancement_view = None;
        self.stats = None;
        self.toasts.clear();
        self.time = None;
        self.weather = None;
        self.thunder = false;
        self.open_recipe_book = false;
        self.recipe_alternatives = None;
        self.creative_tab = None;
        self.hardcore = false;
        self.gamerules.clear();
        self.dimension = None;
        self.place.clear();
        self.commands.clear();
        self.press.clear();
        self.carts.clear();
        self.pots.clear();
        self.projectiles.clear();
        self.signs.clear();
        self.decor.clear();
        self.brush.clear();
        self.open_block = None;
        self.spawn.clear();
        self.spawn_held.clear();
        self.spawn_baby.clear();
        self.spawn_captain.clear();
        self.spawn_effects.clear();
        self.spawn_trial.clear();
        self.spawn_villager.clear();
        self.spawn_dragon.clear();
        self.still_mobs = false;
        self.turn = None;
        self.gateway_age = None;
        self.burning = false;
        self.show.clear();
        self.pose = None;
        self.health = None;
        self.air = None;
        self.food = None;
        self.xp = None;
        self.effects.clear();
        self.orbs.clear();
        self.give.clear();
        self.wear.clear();
        self.offhand = None;
        self.enchants.clear();
        self.dyes.clear();
        self.drop.clear();
    }
}

fn main() {
    launch::begin();
    // The Mac updater's watcher: swaps in the new app once the game has exited.
    #[cfg(target_os = "macos")]
    if std::env::args().nth(1).as_deref() == Some("--finish-update") {
        let rest: Vec<String> = std::env::args().skip(2).collect();
        std::process::exit(update::install::finish_mac(&rest));
    }
    // v1.0 R17: the Windows updater's watcher: installs, starts the new
    // version and restores the old one if it doesn't start.
    #[cfg(windows)]
    if std::env::args_os().nth(1).is_some_and(|a| a == update::install::FINISH_WINDOWS) {
        let rest: Vec<std::ffi::OsString> = std::env::args_os().skip(2).collect();
        std::process::exit(update::install::finish_windows(&rest));
    }
    // v1.13 Track 12: before anything else, since it registers what it reads.
    if let Some(code) = check_mod::run(std::env::args_os().skip(1)) {
        std::process::exit(code);
    }
    if std::env::args().len() == 2 {
        match std::env::args().nth(1).as_deref() {
            Some("--version") => {
                println!("VoxelCraft {}", env!("CARGO_PKG_VERSION"));
                return;
            }
            Some("--validate-assets") => {
                let started = std::time::Instant::now();
                if let Err(e) = voxelcraft::assets::validate() {
                    eprintln!("asset validation failed: {e}");
                    std::process::exit(1);
                }
                // Decode the mapped texture as the renderer does, without opening devices.
                let _ = voxelcraft::assets::texture_pixel(0, 0, 0);
                println!(
                    "{}",
                    serde_json::json!({"resources":voxelcraft::assets::RESOURCES.len(),"embedded_bytes":voxelcraft::assets::RESOURCES.iter().map(|r|r.bytes.len()).sum::<usize>(),"validation_ms":started.elapsed().as_secs_f64()*1000.0})
                );
                return;
            }
            Some("--help" | "-h") => {
                println!("{}", usage());
                return;
            }
            _ => {}
        }
    }
    // v1.13: the mods' blocks and items go into the tables before anything
    // reads one, which naming an item in an argument already does.
    if let Err(e) = app::mods::launch(std::env::args().skip(1)) {
        eprintln!("{e}");
        std::process::exit(1);
    }
    launch::mark("mods");
    let args = match parse_args() {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("{msg}");
            std::process::exit(2);
        }
    };
    if args.update_now && args.update_source.is_none() {
        eprintln!("--update-now only works with --update-source");
        std::process::exit(2);
    }
    if args.safe_mode && args.server.is_none() {
        eprintln!("--safeMode only works with --server");
        std::process::exit(2);
    }
    if args.allow_missing_mods && args.server.is_none() {
        eprintln!("--allow-missing-mods only works with --server");
        std::process::exit(2);
    }
    if args.server_port.is_some() && args.server.is_none() {
        eprintln!("--port only works with --server");
        std::process::exit(2);
    }
    // v1.11 Track 0: the dedicated server opens no window and uses no
    // per-user data folder: its world and logs are in its own folder.
    if let Some(dir) = args.server.clone() {
        if args.host_lan.is_some()
            || args.join.is_some()
            || args.world.is_some()
            || args.new_world
            || args.screenshot.is_some()
            || args.bench_render
            || args.benchmark_scene.is_some()
            || !args.split_screen.is_empty()
            || args.open_console
            || args.open_menu.is_some()
        {
            eprintln!(
                "--server runs its own world and can't combine with --host-lan, --join, --world, --new, screenshots, \
                 benchmarks, split screen, --open-console or --open-menu"
            );
            std::process::exit(2);
        }
        let own_console = server_console::open();
        // v1.11 Track 1: `server.properties` there configures it.
        let code = app::server::run(&args, dir);
        server_console::close(own_console, code);
        std::process::exit(code);
    }
    if args.benchmark_scene.is_some()
        && (args.benchmark_output.is_none()
            || args.bench_render
            || args.screenshot.is_some()
            || args.open_menu.is_some()
            || args.open_console
            || args.join.is_some()
            || args.host_lan.is_some()
            || args.agent_listen.is_some()
            || !args.split_screen.is_empty())
    {
        eprintln!(
            "live benchmark requires --benchmark-output and cannot combine with screenshots, the legacy render \
             benchmark, menus, the console, LAN, agents or split screen"
        );
        std::process::exit(2);
    }
    if args.benchmark_scene.is_none()
        && (args.benchmark_frame_latency != voxelcraft::performance::DEFAULT_FRAME_LATENCY
            || args.benchmark_window_mode != "windowed"
            || !args.benchmark_gpu_timestamps)
    {
        eprintln!(
            "--benchmark-frame-latency, --benchmark-window-mode and --benchmark-no-gpu-timestamps need --benchmark-scene"
        );
        std::process::exit(2);
    }
    if args.export_music {
        if let Err(e) = audio::export_music("target/music", args.seed.unwrap_or(42)) {
            eprintln!("music export failed: {e}");
            std::process::exit(1);
        }
        return;
    }
    if args.export_sounds {
        if let Err(e) = audio::export_sounds("target/sounds") {
            eprintln!("export failed: {e}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(scene) = args.bench_tick.clone() {
        let options = voxelcraft::tick_bench::Options {
            scene,
            seed: args.seed.unwrap_or(12345),
            render_distance: args.render_distance.unwrap_or(8),
            warmup: args.bench_warmup,
            seconds: args.bench_seconds,
            entity_cull: args.bench_entity_cull,
            ..Default::default()
        };
        match voxelcraft::tick_bench::run(&options) {
            Ok(report) => println!("{report}"),
            Err(e) => {
                eprintln!("tick benchmark: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.bench {
        env_logger::init();
        bench::run(args.seed.unwrap_or(12345), args.render_distance.unwrap_or(8));
        return;
    }
    let data_dir = data::prepare(args.data_dir.as_deref()).unwrap_or_else(|e| {
        eprintln!("Could not prepare VoxelCraft's data folder: {e}");
        std::process::exit(1);
    });
    data::init_logging(&data_dir);
    log::info!("VoxelCraft {} ({}/{})", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    log::info!("data folder: {}", data_dir.display());
    let interactive = args.screenshot.is_none() && !args.bench_render && args.benchmark_scene.is_none();
    let event_loop = EventLoop::new().unwrap_or_else(|e| display_error::exit(&data_dir, interactive, e));
    // v1.0 R17b: macOS Command-Q becomes a close request the game answers.
    app::mac_quit::install();
    event_loop.set_control_flow(ControlFlow::Poll);
    launch::mark("data and event loop");
    let mut app = app::App::new(args, data_dir.join("saves"));
    if let Err(e) = event_loop.run_app(&mut app) {
        display_error::exit(&data_dir, interactive, e);
    }
    if let Some(reason) = app.graphics_error {
        display_error::exit(&data_dir, interactive, reason);
    }
}

/// v1.11: the dedicated server's console on Windows. A release build is a
/// Windows (GUI) program, so started from Explorer or a command prompt it
/// has no console and reads nothing: the server would stop at once. It
/// opens a console window of its own then, unless its input is redirected
/// (a file or a pipe, as a service manager or the tests give it).
#[cfg(target_os = "windows")]
mod server_console {
    use std::ffi::c_void;

    type Handle = *mut c_void;
    const STD_INPUT_HANDLE: u32 = -10i32 as u32;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    const FILE_TYPE_DISK: u32 = 1;
    const FILE_TYPE_PIPE: u32 = 3;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleWindow() -> Handle;
        fn GetStdHandle(which: u32) -> Handle;
        fn SetStdHandle(which: u32, handle: Handle) -> i32;
        fn GetFileType(handle: Handle) -> u32;
        fn AllocConsole() -> i32;
    }

    /// A handle that is a redirected file or pipe.
    fn redirected(handle: Handle) -> bool {
        // SAFETY: `GetFileType` takes any handle value, null and invalid
        // ones included (it returns `FILE_TYPE_UNKNOWN` for them).
        !handle.is_null()
            && handle as isize != -1
            && matches!(unsafe { GetFileType(handle) }, FILE_TYPE_DISK | FILE_TYPE_PIPE)
    }

    /// Opens a console when the server has none and its input isn't
    /// redirected; output that was redirected stays so. True when one was
    /// opened.
    pub fn open() -> bool {
        // SAFETY: plain kernel32 calls on this process's own standard
        // handles, before any other thread uses them.
        unsafe {
            if !GetConsoleWindow().is_null() || redirected(GetStdHandle(STD_INPUT_HANDLE)) {
                return false;
            }
            let kept: Vec<(u32, Handle)> = [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE]
                .into_iter()
                .map(|which| (which, GetStdHandle(which)))
                .filter(|&(_, handle)| redirected(handle))
                .collect();
            if AllocConsole() == 0 {
                return false;
            }
            for (which, handle) in kept {
                SetStdHandle(which, handle);
            }
            true
        }
    }

    /// Keeps a console the server opened up for a while after it failed,
    /// so its last lines can be read before the window closes. (Its
    /// console thread may still be reading input, so this doesn't wait
    /// for a key.)
    pub fn close(opened: bool, code: i32) {
        if opened && code != 0 {
            eprintln!("The server stopped; this window closes in 60 seconds (the log is in logs/latest.log)");
            std::thread::sleep(std::time::Duration::from_secs(60));
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod server_console {
    pub fn open() -> bool {
        false
    }

    pub fn close(_opened: bool, _code: i32) {}
}
