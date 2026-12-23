//! Java's Play Multiplayer screen (`JoinMultiplayerScreen` and
//! `ServerSelectionList`), with Add Server and Edit (`ManageServerScreen`),
//! Delete's question (`ConfirmScreen`), Direct Connection
//! (`DirectJoinServerScreen`) and the connecting screen (`ConnectScreen`).
//!
//! v1.11 Track 3: the list shows the saved servers (`servers.dat`, see
//! [`voxelcraft::lan::server_list`]), then the LAN scanning line, then the
//! games found on the local network, as Java 26.4's does. Each saved
//! server is pinged off the UI thread, at most [`status::MAX_PINGS`] at
//! once across every open screen, for its message of the day, player count,
//! version, favicon and latency ([`voxelcraft::lan::status`]). Saved rows
//! move with Shift+Up/Down or the arrows over their icon; a click on the
//! icon's right half joins. The footer has Java's seven buttons: Join
//! Server, Direct Connection and Add Server (100 wide), then Edit, Delete,
//! Refresh and Back (74 wide); F5 refreshes too.
//!
//! VoxelCraft needs a profile name to join, so the header has a Local
//! Profile field where Java's has none. VoxelCraft sends no server resource
//! packs, so Edit Server Info has no Server Resource Packs button (the
//! saved `acceptTextures` value is kept). A row's tooltip shows what Java
//! shows over its signal bars and its player count together. Java's GUI
//! sprites (signal bars, the red cross, the join and move arrows) are drawn
//! as shapes.

use std::cell::RefCell;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use crossbeam_channel::{Receiver, Sender};
use voxelcraft::lan::mods::{Listed, ModList};
use voxelcraft::lan::server_list::{self, ServerData, ServerList};
use voxelcraft::lan::status::{self, Failure, Pinged};
use voxelcraft::text::Text;
use winit::keyboard::KeyCode;

use super::{Action, TitleHost, mods_differ};
use crate::app::gui::{
    BUTTON_H, Confirm, GREY, Key, Look, Notice, Raw, Rect, Screen, Size, Step, TextField, Widget, fit, style,
};
use crate::render::ui::{Color, Ui, WHITE, rgb};

/// Java's `HeaderAndFooterLayout(this, 33, 60)`, with room for the Local
/// Profile field.
const HEADER: f32 = 49.0;
const FOOTER: f32 = 60.0;
/// Java's server list rows.
const ROW_W: f32 = 305.0;
const ROW_H: f32 = 36.0;
const ICON: f32 = 32.0;
const PROFILE_MAX: usize = 24;
const DOUBLE_CLICK_MS: u128 = 250;
/// Java's row text (`-8355712`, 0xFF808080).
const LINE_GREY: Color = rgb(style::token::MENU_DIM);
/// `ChatFormatting.RED`, `GRAY` and `DARK_GRAY`.
const RED: Color = rgb(0xFF5555);
const GRAY: Color = rgb(0xAAAAAA);
const CHAT_DARK_GRAY: Color = rgb(0x555555);
/// `multiplayer.status.cannot_connect`'s colour (`-65536`).
const PURE_RED: u32 = 0xFF0000;
const PROFILE_LABEL: &str = "Local Profile";
/// `selectServer.defaultName`, VoxelCraft's for Java's "Minecraft Server".
pub(in crate::app) const DEFAULT_NAME: &str = "VoxelCraft Server";
const SCANNING: &str = "Scanning for games on your local network";
const CANT_CONNECT: &str = "Can't connect to server";
const CANT_RESOLVE: &str = "Can't resolve hostname";
const PINGING: &str = "Pinging...";
/// Java's connection failure screen (`DisconnectedScreen`).
const FAILED: &str = "Failed to connect to the server";
pub(super) const TO_SERVER_LIST: &str = "Back to Server List";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Id {
    Profile,
    /// A saved server, by its place in the list.
    Saved(usize),
    /// The LAN scanning line.
    Header,
    /// A LAN game, by its place among those found.
    Server(usize),
    Join,
    Direct,
    Add,
    Edit,
    Delete,
    Refresh,
    Back,
}

/// `ServerData.State`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::app) enum State {
    #[default]
    Initial,
    Pinging,
    Unreachable,
    Incompatible,
    Successful,
}

/// What a row shows right of its name (`ServerData.status`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::app) enum Count {
    #[default]
    Nothing,
    /// `multiplayer.status.unknown`: the server sent no player counts.
    Unknown,
    Players(i32, i32),
}

/// What the list shows of a saved server between pings (`ServerData`'s
/// fields that aren't saved).
#[derive(Clone, Debug, Default)]
pub(in crate::app) struct Shown {
    pub state: State,
    /// The message of the day, "Pinging...", or why there is none.
    pub motd: Option<Text>,
    pub count: Count,
    pub version: String,
    pub ping: u64,
    /// The player sample, with Java's "... and N more ..." line.
    pub players: Vec<String>,
    /// v1.13 Track 11: what the server says about its mods.
    pub mods: Option<Listed>,
    /// The ping running for this row; `None` while it waits for a thread.
    ticket: Option<u64>,
}

impl Shown {
    /// The row's tooltip: Java's over the signal bars (`statusIconTooltip`),
    /// then the player sample over the count (`onlinePlayersTooltip`).
    pub fn tooltip(&self) -> String {
        let (icon, players) = match self.state {
            State::Initial | State::Pinging => (PINGING.to_string(), false),
            State::Unreachable => ("(no connection)".to_string(), false),
            State::Incompatible => ("Incompatible version!".to_string(), true),
            State::Successful => (format!("{} ms", self.ping), true),
        };
        let mut lines = vec![icon];
        if players {
            lines.extend(self.players.iter().cloned());
        }
        lines.join("\n")
    }
}

/// The saved list as the screens share it: the servers, what each row
/// shows and the selected row.
pub(in crate::app) struct Saved {
    dir: PathBuf,
    pub list: ServerList,
    pub shown: Vec<Shown>,
    pub selected: Option<usize>,
}

pub(in crate::app) type Shared = Rc<RefCell<Saved>>;

impl Saved {
    /// `ServerList.load` from the folder holding `options.txt`.
    pub fn load(dir: &Path) -> Self {
        let list = ServerList::load(dir);
        let shown = vec![Shown::default(); list.servers.len()];
        Self { dir: dir.to_path_buf(), list, shown, selected: None }
    }

    /// `ServerList.save`; a failure is logged (Java logs and carries on).
    fn save(&self) {
        let _ = self.list.save(&self.dir);
    }

    /// `addServerCallback`: listed (unhidden if Direct Connection kept the
    /// address), saved, and nothing selected.
    pub fn add(&mut self, server: ServerData) {
        let i = self.list.add_named(server);
        self.shown.insert(i.min(self.shown.len()), Shown::default());
        self.selected = None;
        self.save();
    }

    /// `editServerCallback`: the new name and address, pinged again.
    pub fn edit(&mut self, i: usize, name: String, ip: String) {
        let Some(server) = self.list.servers.get_mut(i) else { return };
        server.name = name;
        server.ip = ip;
        self.shown[i] = Shown::default();
        self.save();
    }

    /// `deleteCallback`.
    pub fn delete(&mut self, i: usize) {
        if i < self.list.servers.len() {
            self.list.servers.remove(i);
            self.shown.remove(i);
        }
        self.selected = None;
        self.save();
    }

    /// `ServerList.swap`, the selection moving with the server.
    pub fn swap(&mut self, a: usize, b: usize) {
        if a.max(b) >= self.list.servers.len() {
            return;
        }
        self.list.swap(a, b);
        self.shown.swap(a, b);
        if self.selected == Some(a) {
            self.selected = Some(b);
        } else if self.selected == Some(b) {
            self.selected = Some(a);
        }
        self.save();
    }

    /// `directJoinCallback`: an address not saved yet is kept hidden.
    fn remember_direct(&mut self, ip: &str) {
        if self.list.remember_direct(DEFAULT_NAME, ip) {
            self.save();
        }
    }

    /// `ServerStatusPinger`'s callbacks and `refreshStatus` for row `i`.
    /// Returns whether the saved data (the favicon) changed.
    fn apply(&mut self, i: usize, result: Result<Pinged, Failure>) -> bool {
        let (Some(shown), Some(server)) = (self.shown.get_mut(i), self.list.servers.get_mut(i)) else { return false };
        let failed = |why: &str| Some(Text::colored(why, PURE_RED));
        match result {
            Err(Failure::UnknownHost) => {
                shown.state = State::Unreachable;
                shown.motd = failed(CANT_RESOLVE);
                false
            }
            Err(Failure::CantConnect(e)) => {
                log::error!("Can't ping {}: {e}", server.ip);
                shown.state = State::Unreachable;
                shown.motd = failed(CANT_CONNECT);
                false
            }
            Ok(Pinged { status: Some(status), ping, .. }) => {
                shown.motd = Some(status.description);
                let version = status.version.unwrap_or(status::Version { name: "Old".into(), protocol: 0 });
                shown.version = version.name.clone();
                (shown.count, shown.players) = match status.players {
                    Some(p) => {
                        let mut lines = p.sample.clone();
                        if !p.sample.is_empty() && (p.sample.len() as i64) < i64::from(p.online) {
                            lines.push(format!("... and {} more ...", i64::from(p.online) - p.sample.len() as i64));
                        }
                        (Count::Players(p.online, p.max), lines)
                    }
                    None => (Count::Unknown, Vec::new()),
                };
                shown.mods = status.mods;
                let mut changed = false;
                if let Some(icon) = status.favicon
                    && server.icon.as_ref() != Some(&icon)
                {
                    // `ServerData.validateIcon`, then `FaviconTexture.upload`'s
                    // 64 x 64: an icon the list can't show is dropped.
                    let icon = match voxelcraft::title::icon::decode(&icon) {
                        Ok(_) => Some(icon),
                        Err(_) => {
                            log::error!("Invalid icon for server {} ({})", server.name, server.ip);
                            None
                        }
                    };
                    changed = server.icon != icon;
                    server.icon = icon;
                }
                // Without the ping's echo the row stays pinging, as Java's.
                if let Some(ms) = ping {
                    shown.ping = ms;
                    shown.state = if version.compatible() { State::Successful } else { State::Incompatible };
                }
                changed
            }
            Ok(Pinged { status: None, legacy, .. }) => {
                log::error!("Can't ping {}: no status", server.ip);
                shown.motd = failed(CANT_CONNECT);
                shown.count = Count::Nothing;
                match legacy {
                    Some(v) => {
                        shown.state = State::Incompatible;
                        shown.version = v.name;
                    }
                    // Nothing came back at all: not still pinging.
                    None => shown.state = State::Unreachable,
                }
                false
            }
        }
    }
}

/// Pings running in every Multiplayer screen, Java's five pinging threads.
static PINGS: AtomicUsize = AtomicUsize::new(0);

/// Frees a pinging slot when its thread ends, however it ends.
struct Running;

impl Drop for Running {
    fn drop(&mut self) {
        PINGS.fetch_sub(1, Ordering::SeqCst);
    }
}

type Reply = (u64, Result<Pinged, Failure>);

/// Starts each row's ping on its own thread (`ServerSelectionList.THREAD_POOL`)
/// and takes the answers back on the UI thread.
struct Pinger {
    tx: Sender<Reply>,
    rx: Receiver<Reply>,
    next: u64,
}

impl Pinger {
    fn new() -> Self {
        let (tx, rx) = crossbeam_channel::unbounded();
        Self { tx, rx, next: 1 }
    }

    /// Pings `ip` on a thread of its own and says under which number it
    /// will answer; `None` while every thread is busy.
    fn start(&mut self, ip: String) -> std::io::Result<Option<u64>> {
        if PINGS.try_update(Ordering::SeqCst, Ordering::SeqCst, |n| (n < status::MAX_PINGS).then_some(n + 1)).is_err() {
            return Ok(None);
        }
        let ticket = self.next;
        self.next += 1;
        let tx = self.tx.clone();
        let spawned = std::thread::Builder::new().name("Server Pinger".into()).spawn(move || {
            let _running = Running;
            let _ = tx.send((ticket, status::ping(&ip)));
        });
        if let Err(e) = spawned {
            PINGS.fetch_sub(1, Ordering::SeqCst);
            return Err(e);
        }
        Ok(Some(ticket))
    }

    fn tick(&mut self, saved: &mut Saved, lan: &mut LanMods, servers: &[voxelcraft::lan::Advertisement]) {
        let mut changed = false;
        while let Ok((ticket, result)) = self.rx.try_recv() {
            if let Some(i) = saved.shown.iter().position(|s| s.ticket == Some(ticket)) {
                changed |= saved.apply(i, result);
            } else {
                lan.answered(ticket, result);
            }
        }
        if changed {
            saved.save();
        }
        for i in 0..saved.shown.len() {
            let shown = &mut saved.shown[i];
            // `pingIfNeeded`.
            if shown.state == State::Initial {
                *shown = Shown { state: State::Pinging, ..Shown::default() };
            }
            if shown.state != State::Pinging || shown.ticket.is_some() {
                continue;
            }
            match self.start(saved.list.servers[i].ip.clone()) {
                Ok(None) => return,
                Ok(ticket) => {
                    shown.ticket = ticket;
                    shown.motd = Some(Text::plain(PINGING));
                }
                Err(e) => {
                    saved.apply(i, Err(Failure::CantConnect(e.to_string())));
                }
            }
        }
        lan.tick(self, servers);
    }
}

/// v1.13 Track 11: the mods of the LAN games found. An announcement has
/// room for how many there are and whether they fit; their names come from
/// one status ping of each game that has any.
#[derive(Default)]
struct LanMods(Vec<LanGame>);

struct LanGame {
    address: SocketAddr,
    announced: Listed,
    ticket: Option<u64>,
    answer: Option<Listed>,
}

impl LanMods {
    fn tick(&mut self, pinger: &mut Pinger, servers: &[voxelcraft::lan::Advertisement]) {
        let modded = || servers.iter().filter_map(|s| Some((s.address, s.mods.as_ref()?)));
        self.0.retain(|g| modded().any(|(a, mods)| a == g.address && *mods == g.announced));
        for (address, mods) in modded() {
            if self.0.iter().any(|g| g.address == address) {
                continue;
            }
            // A ping that can't start isn't tried again: the row does
            // without the names.
            let Some(ticket) = pinger.start(address.to_string()).map_or(Some(None), |t| t.map(Some)) else { return };
            self.0.push(LanGame { address, announced: mods.clone(), ticket, answer: None });
        }
    }

    fn answered(&mut self, ticket: u64, result: Result<Pinged, Failure>) {
        if let Some(game) = self.0.iter_mut().find(|g| g.ticket == Some(ticket))
            && let Ok(Pinged { status: Some(status), .. }) = result
        {
            game.answer = status.mods;
        }
    }

    /// What is known of the mods of the game at `address`.
    fn of<'a>(&'a self, server: &'a voxelcraft::lan::Advertisement) -> Option<&'a Listed> {
        let answer = self.0.iter().find(|g| g.address == server.address).and_then(|g| g.answer.as_ref());
        answer.or(server.mods.as_ref())
    }
}

/// What is selected: a saved server or a LAN game.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pick {
    Saved(usize),
    Lan(SocketAddr),
}

pub(in crate::app) struct Multiplayer {
    discovery: Result<voxelcraft::lan::Discovery, String>,
    profile: TextField,
    saved: Shared,
    pinger: Pinger,
    lan_mods: LanMods,
    /// This game's mods, as a server would be told them.
    ours: ModList,
    lan_selected: Option<SocketAddr>,
    focused: Option<Id>,
    last_click: Option<(Id, Instant)>,
    mouse: (f32, f32),
}

impl Multiplayer {
    pub fn new<H: TitleHost>(host: &H) -> Self {
        Self {
            discovery: Self::scan(),
            profile: TextField::with_text(host.profile(), PROFILE_MAX),
            saved: Rc::new(RefCell::new(Saved::load(host.saves_dir()))),
            pinger: Pinger::new(),
            lan_mods: LanMods::default(),
            ours: host.mods(),
            lan_selected: None,
            focused: None,
            last_click: None,
            mouse: (-1.0, -1.0),
        }
    }

    /// The list the screens share (Direct Connection opened over this
    /// screen by `--open-menu direct` takes it too).
    pub fn saved(&self) -> Shared {
        self.saved.clone()
    }

    fn scan() -> Result<voxelcraft::lan::Discovery, String> {
        voxelcraft::lan::Discovery::new().map_err(|e| e.to_string())
    }

    fn servers(&self) -> &[voxelcraft::lan::Advertisement] {
        self.discovery.as_ref().map_or(&[], |d| &d.servers)
    }

    fn list_rect((sw, sh): Size) -> Rect {
        [((sw - ROW_W) / 2.0).floor(), HEADER, ROW_W + 14.0, (sh - HEADER - FOOTER).max(ROW_H)]
    }

    fn row(i: usize, size: Size) -> Rect {
        let [x, top, ..] = Self::list_rect(size);
        [x, top + 4.0 + i as f32 * ROW_H, ROW_W, ROW_H]
    }

    fn pick(&self) -> Option<Pick> {
        let saved = self.saved.borrow();
        if let Some(i) = saved.selected.filter(|&i| i < saved.list.servers.len()) {
            return Some(Pick::Saved(i));
        }
        self.lan_selected.filter(|a| self.servers().iter().any(|s| s.address == *a)).map(Pick::Lan)
    }

    fn select(&mut self, id: Id) {
        match id {
            Id::Saved(i) => {
                self.saved.borrow_mut().selected = Some(i);
                self.lan_selected = None;
            }
            Id::Server(k) => {
                self.saved.borrow_mut().selected = None;
                self.lan_selected = self.servers().get(k).map(|s| s.address);
            }
            _ => {}
        }
    }

    /// `Entry.join`: a saved server's address or a LAN game's.
    fn join_selected<H: TitleHost>(&mut self, host: &mut H) -> Step<H> {
        let address = match self.pick() {
            Some(Pick::Saved(i)) => self.saved.borrow().list.servers[i].ip.clone(),
            Some(Pick::Lan(a)) => a.to_string(),
            None => return Step::Stay,
        };
        host.set_profile(self.profile.text());
        connect(host, address)
    }

    /// Java's Refresh makes the screen anew: the list read again, every
    /// server pinged again and LAN games looked for again.
    fn refresh<H: TitleHost>(&mut self, host: &mut H) -> Step<H> {
        host.set_profile(self.profile.text());
        // The old socket holds the discovery port until it's dropped.
        self.discovery = Err(String::new());
        Step::replace(Self::new(host))
    }

    /// Shift+Up/Down (`OnlineServerEntry.keyPressed`) and the icon's arrows:
    /// moves saved row `i` by `by`, if it can go there.
    fn shift(&mut self, i: usize, by: isize) -> bool {
        let mut saved = self.saved.borrow_mut();
        let Some(j) = i.checked_add_signed(by).filter(|&j| j < saved.list.servers.len()) else { return false };
        saved.swap(i, j);
        saved.selected = Some(j);
        // The rows changed places: a click on the server now in this row
        // doesn't finish a double click begun on the one that left it.
        self.last_click = None;
        true
    }

    fn draw_saved<H: TitleHost>(&self, host: &H, ui: &mut Ui, i: usize, [x, y, w, h]: Rect, look: Look) {
        let saved = self.saved.borrow();
        let (Some(server), Some(shown)) = (saved.list.servers.get(i), saved.shown.get(i)) else { return };
        style::row(ui, [x, y, w, h], saved.selected == Some(i), look.hovered, look.focused);
        let (cx, cy, cw) = (x + 2.0, y + 2.0, w - 4.0);
        let text_x = cx + ICON + 3.0;
        ui.text(text_x, cy + 1.0, &fit(&server.name, cw - ICON - 3.0), WHITE);
        if let Some(motd) = &shown.motd {
            for (k, line) in voxelcraft::text::wrap(motd, (cw - ICON - 2.0) as i32).iter().take(2).enumerate() {
                ui.styled(text_x, cy + 12.0 + 9.0 * k as f32, line, LINE_GREY);
            }
        }
        let key = server.icon.as_deref().map(|png| (icon_key(&server.ip, png), png));
        match key.and_then(|(key, png)| host.server_icon(&key, png)) {
            Some(part) => ui.image(cx, cy, ICON, ICON, part, WHITE),
            None => crate::app::gui::bevel(ui, [cx, cy, ICON, ICON], [0.24, 0.24, 0.24, 1.0], false),
        }
        let icon_x = cx + cw - 10.0 - 5.0;
        draw_signal(ui, icon_x, cy, shown, i);
        let mut status: Vec<(String, Color)> = match (shown.state, shown.count) {
            (State::Incompatible, _) => vec![(shown.version.clone(), RED)],
            (_, Count::Players(n, max)) => {
                vec![(n.to_string(), GRAY), ("/".into(), CHAT_DARK_GRAY), (max.to_string(), GRAY)]
            }
            (_, Count::Unknown) => vec![("???".into(), CHAT_DARK_GRAY)],
            (_, Count::Nothing) => Vec::new(),
        };
        // v1.13 Track 11: how many mods it has, red when they don't fit.
        if shown.state == State::Successful {
            let fits = mods_differ::fits(shown.mods.as_ref(), &self.ours);
            let text = shown.mods.as_ref().map(mods_differ::count);
            if let Some(text) = text.or_else(|| (!fits).then(|| "no mods".into())) {
                status.insert(0, (format!("{text}  "), if fits { GRAY } else { RED }));
            }
        }
        let width: f32 = status.iter().map(|(t, _)| Ui::text_width(t)).sum();
        let mut at = icon_x - width - 5.0;
        for (text, color) in &status {
            at += ui.text(at, cy + 1.0, text, *color);
        }
        if look.hovered {
            self.draw_icon_controls(ui, [cx, cy], i, saved.list.servers.len());
        }
    }

    /// Java's hovered icon: a wash, the join arrow on its right half and the
    /// move arrows on its left, each brighter under the mouse.
    fn draw_icon_controls(&self, ui: &mut Ui, [cx, cy]: [f32; 2], i: usize, n: usize) {
        ui.rect(cx, cy, ICON, ICON, crate::app::gui::style::argb(voxelcraft::title::icon::HOVER_FILL));
        let at = icon_part(self.mouse.0 - cx, self.mouse.1 - cy);
        let shade = |on: bool| if on { WHITE } else { GREY };
        ui.text_scaled(cx + 18.0, cy + 8.0, ">", shade(at == Some(Part::Join)), 2.0);
        if i > 0 {
            arrow(ui, cx + 8.0, cy + 5.0, true, shade(at == Some(Part::Up)));
        }
        if i + 1 < n {
            arrow(ui, cx + 8.0, cy + 22.0, false, shade(at == Some(Part::Down)));
        }
    }
}

/// The atlas key of a server's favicon: its address and the bytes' hash
/// (no world folder holds a NUL).
fn icon_key(ip: &str, png: &[u8]) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    png.hash(&mut hasher);
    format!("\0server\0{ip}\0{:016x}", hasher.finish())
}

/// The part of a 32-pixel icon at (`x`, `y`) from its top left
/// (`SelectableEntry.mouseOverRightHalf` and the left quarters).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Join,
    Up,
    Down,
}

fn icon_part(x: f32, y: f32) -> Option<Part> {
    let (x, y, size) = (x.floor() as i32, y.floor() as i32, ICON as i32);
    if !(0..size).contains(&x) || !(0..size).contains(&y) {
        return None;
    }
    Some(match (x >= size / 2, y >= size / 2) {
        (true, _) => Part::Join,
        (false, false) => Part::Up,
        (false, true) => Part::Down,
    })
}

/// A small filled triangle pointing up or down, its tip at (`x`, `y`)
/// (pointing up) or its base there (pointing down).
fn arrow(ui: &mut Ui, x: f32, y: f32, up: bool, color: Color) {
    for r in 0..5 {
        let half = if up { r } else { 4 - r } as f32;
        ui.rect(x - half, y + r as f32, 2.0 * half + 1.0, 1.0, color);
    }
}

/// The 10 x 8 status icon (`server_list/ping_1..5`, `pinging_1..5`,
/// `unreachable` and `incompatible`), drawn as bars and a cross.
fn draw_signal(ui: &mut Ui, x: f32, y: f32, shown: &Shown, index: usize) {
    let bars = |ui: &mut Ui, lit: &dyn Fn(usize) -> Option<Color>| signal_bars(ui, x, y, lit);
    match shown.state {
        State::Unreachable | State::Incompatible => {
            let red = rgb(0xDD0000);
            for t in 0..7 {
                ui.rect(x + 1.5 + t as f32, y + 0.5 + t as f32 * 7.0 / 6.0, 1.0, 1.0, red);
                ui.rect(x + 7.5 - t as f32, y + 0.5 + t as f32 * 7.0 / 6.0, 1.0, 1.0, red);
            }
        }
        // `refreshStatus`: before the ping starts, one bar.
        State::Initial => bars(ui, &|i| (i == 0).then_some(rgb(0xDD0000))),
        // Java's animation: frame `(millis / 100 + index * 2) & 7`, folded at 4.
        State::Pinging => {
            let millis = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis()) as usize;
            let mut frame = (millis / 100 + index * 2) & 7;
            if frame > 4 {
                frame = 8 - frame;
            }
            bars(ui, &|i| (i == frame).then_some(rgb(0xA0A0A0)));
        }
        State::Successful => {
            draw_ping(ui, x, y, crate::app::tab_list::bars(u32::try_from(shown.ping).unwrap_or(u32::MAX)));
        }
    }
}

/// The 10 x 8 bars with the first `lit` of them on.
pub(in crate::app) fn draw_ping(ui: &mut Ui, x: f32, y: f32, lit: usize) {
    let color = if lit == 1 { rgb(0xDD0000) } else { rgb(0x00DD00) };
    signal_bars(ui, x, y, &|i| (i < lit).then_some(color));
}

fn signal_bars(ui: &mut Ui, x: f32, y: f32, lit: &dyn Fn(usize) -> Option<Color>) {
    const HEIGHTS: [f32; 5] = [2.0, 3.0, 5.0, 6.0, 8.0];
    for (i, h) in HEIGHTS.iter().enumerate() {
        let bx = x + 2.0 * i as f32;
        ui.rect(bx + 1.0, y + 8.0 - h + 1.0, 1.0, *h - 1.0, [0.0, 0.0, 0.0, 1.0]);
        ui.rect(bx, y + 8.0 - h, 1.0, *h, lit(i).unwrap_or(rgb(0x3F3F3F)));
    }
}

/// Starts connecting to `address` behind Java's connecting screen, as
/// Direct Connection and a saved server's Join both do.
pub(super) fn connect<H: TitleHost>(host: &mut H, address: String) -> Step<H> {
    if !voxelcraft::control::valid_name(host.profile()) {
        return Step::push(
            Notice::new(FAILED, vec!["Your Local Profile name must be 1 to 24 letters, digits or underscores.".into()])
                .button(TO_SERVER_LIST),
        );
    }
    crate::app::lan::save_lan_profile(host.saves_dir(), host.profile());
    let (tx, rx) = crossbeam_channel::bounded(1);
    let profile = host.profile().to_string();
    let (joining, mods) = (profile.clone(), host.mods());
    std::thread::spawn(move || {
        let result = (|| {
            // `ServerAddress.parseString` and the resolver; Java's
            // `disconnect.unknownHost`.
            let addresses = status::resolve(&address).ok_or_else(|| "Unknown host".to_string())?;
            let mut last = "No address found".to_string();
            for address in addresses {
                match voxelcraft::lan::Connection::connect_with(address, &joining, mods.clone()) {
                    Ok(c) => return Ok(c),
                    Err(e) => last = e.to_string(),
                }
            }
            Err(last)
        })();
        let _ = tx.send(result);
    });
    Step::push(Connecting { rx, profile })
}

impl<H: TitleHost> Screen<H> for Multiplayer {
    type Id = Id;

    fn title(&self, _: &H) -> String {
        "Play Multiplayer".into()
    }

    fn widgets(&self, _: &H, size: Size) -> Vec<Widget<Id>> {
        let (sw, sh) = size;
        let cx = (sw / 2.0).floor();
        let label = Ui::text_width(PROFILE_LABEL) + 4.0;
        let left = (cx - (label + 150.0) / 2.0).floor();
        let mut out = vec![
            Widget::field(Id::Profile, [left + label, 21.0, 150.0, BUTTON_H])
                .tooltip("The name other players see: 1 to 24 letters, digits or underscores."),
        ];
        let saved = self.saved.borrow();
        let n = saved.list.servers.len();
        for (i, shown) in saved.shown.iter().enumerate() {
            let mut tooltip = shown.tooltip();
            if shown.state == State::Successful {
                for line in mods_differ::tooltip(shown.mods.as_ref(), &self.ours) {
                    tooltip.push('\n');
                    tooltip.push_str(&line);
                }
            }
            out.push(Widget::custom(Id::Saved(i), Self::row(i, size)).scrolling().tooltip(tooltip));
        }
        // `LANHeader`: drawn by `draw`, a row of the list that takes no input.
        out.push(Widget::label(Id::Header, Self::row(n, size), "").scrolling());
        for (k, server) in self.servers().iter().enumerate() {
            let mut row = Widget::custom(Id::Server(k), Self::row(n + 1 + k, size)).scrolling();
            if let Some(v) = server.version.as_deref().filter(|v| *v != voxelcraft::lan::GAME_VERSION) {
                row = row.tooltip(format!("Incompatible version! This game needs VoxelCraft {v}."));
            } else {
                let lines = mods_differ::tooltip(self.lan_mods.of(server), &self.ours);
                if !lines.is_empty() {
                    row = row.tooltip(lines.join("\n"));
                }
            }
            out.push(row);
        }
        drop(saved);
        let pick = self.pick();
        let valid = voxelcraft::control::valid_name(self.profile.text());
        let on_saved = matches!(pick, Some(Pick::Saved(_)));
        let (row1, row2) = ((sh - FOOTER + 8.0).floor(), (sh - FOOTER + 32.0).floor());
        let left = cx - 154.0;
        let top = |c: f32| [left + c * 104.0, row1, 100.0, BUTTON_H];
        let bottom = |c: f32| [left + c * 78.0, row2, 74.0, BUTTON_H];
        out.extend([
            Widget::button(Id::Join, top(0.0), "Join Server").primary().enabled(pick.is_some() && valid),
            Widget::button(Id::Direct, top(1.0), "Direct Connection").enabled(valid),
            Widget::button(Id::Add, top(2.0), "Add Server"),
            Widget::button(Id::Edit, bottom(0.0), "Edit").enabled(on_saved),
            Widget::button(Id::Delete, bottom(1.0), "Delete").enabled(on_saved),
            Widget::button(Id::Refresh, bottom(2.0), "Refresh"),
            Widget::button(Id::Back, bottom(3.0), "Back"),
        ]);
        out
    }

    fn activate(&mut self, host: &mut H, id: Id) -> Step<H> {
        match id {
            Id::Profile | Id::Header => Step::Stay,
            Id::Saved(_) | Id::Server(_) => {
                self.select(id);
                self.join_selected(host)
            }
            Id::Join => self.join_selected(host),
            Id::Direct => {
                host.set_profile(self.profile.text());
                Step::push(DirectConnect::new(host.address()).saved(self.saved.clone()))
            }
            Id::Add => Step::push(EditServer::add(self.saved.clone())),
            Id::Edit => match self.pick() {
                Some(Pick::Saved(i)) => Step::push(EditServer::edit(self.saved.clone(), i)),
                _ => Step::Stay,
            },
            Id::Delete => match self.pick() {
                Some(Pick::Saved(i)) => Step::push(confirm_delete(self.saved.clone(), i)),
                _ => Step::Stay,
            },
            Id::Refresh => self.refresh(host),
            Id::Back => {
                host.set_profile(self.profile.text());
                Step::Pop
            }
        }
    }

    /// `OnlineServerEntry.mouseClicked`: the icon's right half joins, its
    /// left quarters move the server; elsewhere a click selects and a double
    /// click joins.
    fn click_point(&mut self, host: &mut H, id: Id, (px, py): (f32, f32)) -> Step<H> {
        if !matches!(id, Id::Saved(_) | Id::Server(_)) {
            return self.activate(host, id);
        }
        self.select(id);
        if let Id::Saved(i) = id {
            let n = self.saved.borrow().list.servers.len();
            match icon_part(px - 2.0, py - 2.0) {
                Some(Part::Join) => return self.join_selected(host),
                Some(Part::Up) if i > 0 => {
                    self.shift(i, -1);
                    return Step::Stay;
                }
                Some(Part::Down) if i + 1 < n => {
                    self.shift(i, 1);
                    return Step::Stay;
                }
                _ => {}
            }
        }
        let double = self.last_click.is_some_and(|(j, t)| j == id && t.elapsed().as_millis() < DOUBLE_CLICK_MS);
        self.last_click = Some((id, Instant::now()));
        if double { self.join_selected(host) } else { Step::Stay }
    }

    fn focus(&mut self, _: &mut H, id: Id) {
        self.focused = Some(id);
        self.select(id);
    }

    /// Shift+Up/Down moves the focused saved server, then the arrow moves
    /// the focus with it; at either end it only moves the focus, as Java's
    /// falls back to the list's own keys.
    fn typed(&mut self, _: &mut H, key: &Key) -> bool {
        if key.shift
            && let Some(Id::Saved(i)) = self.focused
        {
            match key.code {
                KeyCode::ArrowUp => {
                    self.shift(i, -1);
                }
                KeyCode::ArrowDown => {
                    self.shift(i, 1);
                }
                _ => {}
            }
        }
        false
    }

    /// F5 refreshes (`JoinMultiplayerScreen.keyPressed`).
    fn raw(&mut self, host: &mut H, input: Raw) -> Option<Step<H>> {
        matches!(input, Raw::Key(KeyCode::F5)).then(|| self.refresh(host))
    }

    fn pointer(&mut self, _: &mut H, at: (f32, f32), _: bool, _: Size) {
        self.mouse = at;
    }

    fn back(&mut self, host: &mut H) -> Step<H> {
        host.set_profile(self.profile.text());
        Step::Pop
    }

    fn field(&mut self, id: Id) -> Option<&mut TextField> {
        (id == Id::Profile).then_some(&mut self.profile)
    }

    fn field_ref(&self, id: Id) -> Option<&TextField> {
        (id == Id::Profile).then_some(&self.profile)
    }

    fn tick(&mut self, _: &mut H) -> Step<H> {
        if let Ok(discovery) = &mut self.discovery {
            discovery.poll();
        }
        let servers = self.discovery.as_ref().map_or(&[][..], |d| &d.servers);
        self.pinger.tick(&mut self.saved.borrow_mut(), &mut self.lan_mods, servers);
        Step::Stay
    }

    fn list(&self, _: &H, size: Size) -> Option<Rect> {
        Some(Self::list_rect(size))
    }

    fn scroll_step(&self) -> f32 {
        ROW_H / 2.0
    }

    fn title_y(&self, _: Size, _: f32) -> f32 {
        8.0
    }

    fn draw(&self, _: &H, ui: &mut Ui, size: Size, scroll: f32) {
        let cx = (size.0 / 2.0).floor();
        let label = Ui::text_width(PROFILE_LABEL) + 4.0;
        ui.text((cx - (label + 150.0) / 2.0).floor(), 27.0, PROFILE_LABEL, GREY);
        // `LANHeader`: the scanning line and Java's `LoadingDotsWidget`.
        let [_, top, _, h] = Self::list_rect(size);
        let y = Self::row(self.saved.borrow().list.servers.len(), size)[1] - scroll + 2.0;
        if y < top || y + 20.0 > top + h {
            return;
        }
        let centred = |ui: &mut Ui, y: f32, text: &str, color| {
            ui.text((cx - Ui::text_width(text) / 2.0).floor(), y, text, color);
        };
        match &self.discovery {
            Ok(_) => {
                centred(ui, y, SCANNING, WHITE);
                let frame = (std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis()) / 300 % 4) as usize;
                centred(ui, y + 11.0, ["O o o", "o O o", "o o O", "o O o"][frame], LINE_GREY);
            }
            Err(e) => centred(ui, y, &fit(&format!("Can't look for LAN games: {e}"), size.0 - 16.0), RED),
        }
    }

    fn draw_custom(&self, host: &H, ui: &mut Ui, id: Id, rect: Rect, look: Look) {
        let k = match id {
            Id::Saved(i) => return self.draw_saved(host, ui, i, rect, look),
            Id::Server(k) => k,
            _ => return,
        };
        let Some(server) = self.servers().get(k) else { return };
        let [x, y, w, _] = rect;
        style::row(ui, rect, self.lan_selected == Some(server.address), look.hovered, look.focused);
        let (tx, ty) = (x + 2.0 + 35.0, y + 2.0);
        crate::app::gui::bevel(ui, [x + 2.0, ty, ICON, ICON], [0.24, 0.24, 0.24, 1.0], false);
        let room = x + w - 4.0 - tx;
        ui.text(tx, ty + 1.0, "LAN World", WHITE);
        ui.text(tx, ty + 12.0, &fit(&server.name, room), LINE_GREY);
        let detail = match (server.version.as_deref(), server.players) {
            (Some(v), _) if v != voxelcraft::lan::GAME_VERSION => (format!("Needs VoxelCraft {v}"), RED),
            (_, players) => {
                let mut text = server.address.to_string();
                if let Some((n, max)) = players {
                    text.push_str(&format!(" - {n}/{max} players"));
                }
                if let Some(mods) = &server.mods {
                    text.push_str(&format!(" - {}", mods_differ::count(mods)));
                }
                (text, if mods_differ::fits(server.mods.as_ref(), &self.ours) { LINE_GREY } else { RED })
            }
        };
        ui.text(tx, ty + 23.0, &fit(&detail.0, room), detail.1);
    }
}

/// Delete's question (`selectServer.deleteQuestion`, `deleteWarning`).
pub(in crate::app) fn confirm_delete<H: TitleHost>(saved: Shared, i: usize) -> Confirm<H> {
    let name = saved.borrow().list.servers.get(i).map(|s| s.name.clone()).unwrap_or_default();
    Confirm::new(
        "Are you sure you want to remove this server?",
        vec![format!("'{name}' will be lost forever! (A long time!)")],
        "Delete",
        move |_: &mut H| {
            saved.borrow_mut().delete(i);
            Step::Stay
        },
    )
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum EditId {
    Name,
    Address,
    Done,
    Cancel,
}

/// Java's `ManageServerScreen`: "Add Server" or "Edit Server Info", a
/// name, an address, Done (only for an address `ServerAddress` accepts)
/// and Cancel.
pub(in crate::app) struct EditServer {
    saved: Shared,
    /// The server edited; `None` adds one.
    index: Option<usize>,
    name: TextField,
    address: TextField,
}

impl EditServer {
    /// Add Server: both fields empty (`new ServerData("", "")`).
    pub fn add(saved: Shared) -> Self {
        Self::with(saved, None, "", "")
    }

    pub fn edit(saved: Shared, i: usize) -> Self {
        let (name, ip) = saved.borrow().list.servers.get(i).map(|s| (s.name.clone(), s.ip.clone())).unwrap_or_default();
        Self::with(saved, Some(i), &name, &ip)
    }

    fn with(saved: Shared, index: Option<usize>, name: &str, ip: &str) -> Self {
        Self {
            saved,
            index,
            name: TextField::with_text(name, server_list::NAME_MAX).hint(DEFAULT_NAME),
            address: TextField::with_text(ip, server_list::ADDRESS_MAX),
        }
    }

    /// Java's rows (name field 66, address field 106, Done at
    /// `height / 4 + 96 + 18`, Cancel 24 below), raised to fit short windows.
    fn rows((_, sh): Size) -> (f32, f32, f32) {
        let done = (sh / 4.0 + 114.0).min(sh - 48.0).floor();
        let address = 106.0f32.min(done - 28.0);
        (66.0f32.min(address - 40.0), address, done)
    }

    fn valid(&self) -> bool {
        status::valid_address(self.address.text())
    }

    /// `onAdd`: an empty name becomes the default.
    fn done<H: TitleHost>(&mut self) -> Step<H> {
        if !self.valid() {
            return Step::Stay;
        }
        let name = match self.name.text() {
            "" => DEFAULT_NAME.to_string(),
            name => name.to_string(),
        };
        let ip = self.address.text().to_string();
        let mut saved = self.saved.borrow_mut();
        match self.index {
            Some(i) => saved.edit(i, name, ip),
            None => saved.add(ServerData::new(&name, &ip)),
        }
        Step::Pop
    }
}

impl<H: TitleHost> Screen<H> for EditServer {
    type Id = EditId;

    fn title(&self, _: &H) -> String {
        if self.index.is_some() { "Edit Server Info" } else { "Add Server" }.into()
    }

    fn widgets(&self, _: &H, size: Size) -> Vec<Widget<EditId>> {
        let x = (size.0 / 2.0 - 100.0).floor();
        let (name, address, done) = Self::rows(size);
        vec![
            Widget::field(EditId::Name, [x, name, 200.0, BUTTON_H]),
            Widget::field(EditId::Address, [x, address, 200.0, BUTTON_H]),
            Widget::button(EditId::Done, [x, done, 200.0, BUTTON_H], "Done").enabled(self.valid()),
            Widget::button(EditId::Cancel, [x, done + 24.0, 200.0, BUTTON_H], "Cancel"),
        ]
    }

    fn activate(&mut self, _: &mut H, id: EditId) -> Step<H> {
        match id {
            EditId::Name => Step::Stay,
            EditId::Address | EditId::Done => self.done(),
            EditId::Cancel => Step::Pop,
        }
    }

    fn enter_focus(&self, id: EditId) -> Option<EditId> {
        (id == EditId::Name).then_some(EditId::Address)
    }

    fn field(&mut self, id: EditId) -> Option<&mut TextField> {
        match id {
            EditId::Name => Some(&mut self.name),
            EditId::Address => Some(&mut self.address),
            _ => None,
        }
    }

    fn field_ref(&self, id: EditId) -> Option<&TextField> {
        match id {
            EditId::Name => Some(&self.name),
            EditId::Address => Some(&self.address),
            _ => None,
        }
    }

    fn initial_focus(&self) -> Option<EditId> {
        Some(EditId::Name)
    }

    fn title_y(&self, size: Size, _: f32) -> f32 {
        17.0f32.min(Self::rows(size).0 - 49.0).max(2.0)
    }

    fn draw(&self, _: &H, ui: &mut Ui, size: Size, _: f32) {
        let x = (size.0 / 2.0 - 100.0).floor();
        let (name, address, _) = Self::rows(size);
        ui.text(x + 1.0, name - 13.0, "Server Name", GREY);
        ui.text(x + 1.0, address - 12.0, "Server Address", GREY);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum DirectId {
    Address,
    Join,
    Cancel,
}

/// Java's Direct Connection screen: a server address, Join Server, Cancel.
pub(in crate::app) struct DirectConnect {
    address: TextField,
    /// The Multiplayer screen's list, which keeps the address hidden
    /// (`directJoinCallback`); without one, the file on disk does.
    saved: Option<Shared>,
}

impl DirectConnect {
    pub fn new(address: &str) -> Self {
        Self { address: TextField::with_text(address, server_list::ADDRESS_MAX), saved: None }
    }

    pub fn saved(mut self, saved: Shared) -> Self {
        self.saved = Some(saved);
        self
    }

    /// Java's rows (title 20, label 100, field 116, buttons at
    /// `height / 4 + 108` and `+ 132`), raised to fit short windows.
    fn rows((_, sh): Size) -> (f32, f32) {
        let join = (sh / 4.0 + 108.0).min(sh - 48.0).floor();
        (116.0f32.min(join - 28.0), join)
    }

    fn entered(&self) -> &str {
        self.address.text().trim()
    }
}

impl<H: TitleHost> Screen<H> for DirectConnect {
    type Id = DirectId;

    fn title(&self, _: &H) -> String {
        "Direct Connection".into()
    }

    fn widgets(&self, _: &H, size: Size) -> Vec<Widget<DirectId>> {
        let x = (size.0 / 2.0 - 100.0).floor();
        let (field, join) = Self::rows(size);
        // `DirectJoinServerScreen.updateSelectButtonStatus`.
        let valid = status::valid_address(self.entered());
        vec![
            Widget::field(DirectId::Address, [x, field, 200.0, BUTTON_H]),
            Widget::button(DirectId::Join, [x, join, 200.0, BUTTON_H], "Join Server").primary().enabled(valid),
            Widget::button(DirectId::Cancel, [x, join + 24.0, 200.0, BUTTON_H], "Cancel"),
        ]
    }

    fn activate(&mut self, host: &mut H, id: DirectId) -> Step<H> {
        match id {
            DirectId::Address | DirectId::Join => {
                let address = self.entered().to_string();
                if !status::valid_address(&address) {
                    return Step::Stay;
                }
                host.set_address(&address);
                match &self.saved {
                    Some(saved) => saved.borrow_mut().remember_direct(&address),
                    None => {
                        let mut list = ServerList::load(host.saves_dir());
                        if list.remember_direct(DEFAULT_NAME, &address) {
                            let _ = list.save(host.saves_dir());
                        }
                    }
                }
                Step::Pop.then(connect(host, address))
            }
            DirectId::Cancel => Step::Pop,
        }
    }

    fn field(&mut self, id: DirectId) -> Option<&mut TextField> {
        (id == DirectId::Address).then_some(&mut self.address)
    }

    fn field_ref(&self, id: DirectId) -> Option<&TextField> {
        (id == DirectId::Address).then_some(&self.address)
    }

    fn initial_focus(&self) -> Option<DirectId> {
        Some(DirectId::Address)
    }

    fn title_y(&self, size: Size, _: f32) -> f32 {
        20.0f32.min(Self::rows(size).0 - 36.0)
    }

    fn draw(&self, _: &H, ui: &mut Ui, size: Size, _: f32) {
        let x = (size.0 / 2.0 - 100.0).floor();
        ui.text(x + 1.0, Self::rows(size).0 - 16.0, "Server Address", [0.63, 0.63, 0.63, 1.0]);
    }
}

type Connected = Result<voxelcraft::lan::Connection, String>;

/// Java's connecting screen: the status and Cancel.
pub(in crate::app) struct Connecting {
    rx: Receiver<Connected>,
    profile: String,
}

impl<H: TitleHost> Screen<H> for Connecting {
    type Id = ();

    fn title(&self, _: &H) -> String {
        "Connecting to the server...".into()
    }

    fn widgets(&self, _: &H, (sw, sh): Size) -> Vec<Widget<()>> {
        let y = (sh / 4.0 + 132.0).min(sh - 24.0).floor();
        vec![Widget::button((), [(sw / 2.0 - 100.0).floor(), y, 200.0, BUTTON_H], "Cancel")]
    }

    /// Cancel: the connection is dropped if it arrives later.
    fn activate(&mut self, _: &mut H, _: ()) -> Step<H> {
        Step::Pop
    }

    fn tick(&mut self, _: &mut H) -> Step<H> {
        match self.rx.try_recv() {
            Ok(Ok(connection)) => Step::Pop.then(Step::Out(Action::Join(connection, self.profile.clone()))),
            Ok(Err(e)) => Step::replace(Notice::new(FAILED, vec![e]).button(TO_SERVER_LIST)),
            Err(crossbeam_channel::TryRecvError::Empty) => Step::Stay,
            Err(crossbeam_channel::TryRecvError::Disconnected) => Step::replace(
                Notice::new(FAILED, vec!["The connection attempt stopped unexpectedly.".into()]).button(TO_SERVER_LIST),
            ),
        }
    }

    fn title_y(&self, (_, sh): Size, _: f32) -> f32 {
        (sh / 2.0 - 50.0).floor().max(8.0)
    }
}

#[cfg(test)]
mod tests;
