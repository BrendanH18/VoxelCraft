//! v1.13 Track 9: the Mods screen, from the title screen and from Options.
//! A list of every package in the mods folder with its state, and a page
//! for each with what it says about itself, what it adds, what it needs and
//! why it isn't running. It works like the other menus: on any
//! [`OptionsHost`], by mouse, keyboard and controller.
//!
//! A mod is turned on or off in `mods.json`, which the game reads when it
//! starts, so the screen says that a restart is needed. The game has no way
//! to restart itself (the updater restarts it through an installer), so it
//! asks the player to.
//!
//! Everything a mod says about itself is untrusted: the text comes through
//! [`listing::plain`], icons are checked by [`listing::icon`] before they
//! are decoded, and a homepage only opens after the game's link question.

use std::cell::{OnceCell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use voxelcraft::mods::limits;
use voxelcraft::mods::listing::{self, Launch, Listed, State, plain};
use voxelcraft::mods::{Mod, Stopped, Switches};
use voxelcraft::text::Text;

use crate::app::dialogs::LinkConfirm;
use crate::app::gui::{BUTTON_H, Confirm, Look, Notice, Rect, Screen, Size, Step, Widget, fit, style};
use crate::app::options::OptionsHost;
use crate::render::ui::{self, Color, Ui, WHITE, rgb};

const DIM: Color = rgb(style::token::MENU_DIM);
const GREEN: Color = rgb(style::token::MENU_ON);
const YELLOW: Color = rgb(style::token::YELLOW_TEXT);
/// `ChatFormatting.RED`.
const RED: Color = [1.0, 0.33, 0.33, 1.0];

const HEADER: f32 = 33.0;
const FOOTER: f32 = 33.0;
const LINE: f32 = 10.0;
/// The rows are those of Select World.
const ROW_W: f32 = 310.0;
const ROW_H: f32 = 36.0;
const ICON: f32 = 32.0;
/// How many of a page's lines the keyboard and a controller step over at
/// once. A list in the smallest window is higher.
const STEP_LINES: usize = 3;
/// Icons decoded in one tick, so opening the screen never stalls a frame.
const ICONS_PER_TICK: usize = 4;

/// `text` in lines at most `width` wide, long words such as paths broken.
pub(in crate::app) fn lines(text: &str, width: f32) -> Vec<String> {
    let broken = voxelcraft::text::wrap(&Text::plain(text), width as i32);
    broken.iter().map(|l| l.as_str().to_owned()).collect()
}

/// The lines of a message box, which would cut a long path short.
fn message(text: &str) -> Vec<String> {
    lines(text, 270.0)
}

/// The first few names, and how many more there are.
fn names(all: &[String]) -> String {
    const SHOWN: usize = 4;
    let first = all[..all.len().min(SHOWN)].join(", ");
    match all.len().saturating_sub(SHOWN) {
        0 => first,
        more => format!("{first} and {more} more"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Icon {
    /// Not looked at yet.
    Waiting,
    /// It has none that can be used.
    Plain,
    At([f32; 4]),
}

/// What the list and the pages over it share while they are open.
struct Shared {
    dir: Option<PathBuf>,
    all: Vec<Listed>,
    /// What is wrong with the folder or `mods.json`.
    warnings: Vec<String>,
    switches: RefCell<Switches>,
    icons: RefCell<Vec<Icon>>,
}

impl Shared {
    fn new<H: OptionsHost>(host: &H) -> Rc<Shared> {
        let installed = host.installed_mods();
        let all = listing::list(&installed);
        Rc::new(Shared {
            dir: installed.dir().map(|d| std::path::absolute(d).unwrap_or_else(|_| d.to_owned())),
            warnings: listing::folder_warnings(&installed),
            switches: RefCell::new(installed.dir().map(Switches::load).unwrap_or_default()),
            icons: RefCell::new(vec![Icon::Waiting; all.len()]),
            all,
        })
    }

    /// Whether anything waits for a restart.
    fn switched(&self) -> bool {
        self.all.iter().any(|m| m.is_switched(&self.switches.borrow()))
    }

    /// Puts the next few icons into the UI atlas, in the cells the Resource
    /// Packs screen uses while it is open. Past the last cell a mod keeps
    /// its plain picture.
    fn load_icons<H: OptionsHost>(&self, host: &mut H) {
        let mut icons = self.icons.borrow_mut();
        let mut slot = icons.iter().filter(|i| matches!(i, Icon::At(_))).count();
        let mut left = ICONS_PER_TICK;
        for (icon, m) in icons.iter_mut().zip(&self.all).filter(|(i, _)| **i == Icon::Waiting) {
            let Some(package) = m.package.as_ref().filter(|_| slot < ui::PACK_ICON_SLOTS) else {
                *icon = Icon::Plain;
                continue;
            };
            if left == 0 {
                return;
            }
            *icon = match picture(package) {
                Ok(None) => Icon::Plain,
                Ok(Some(pixels)) => {
                    let r = ui::pack_icon_slot(slot);
                    host.upload_ui_image(r, &pixels);
                    slot += 1;
                    left -= 1;
                    Icon::At([r.x as f32, r.y as f32, r.w as f32, r.h as f32])
                }
                Err(e) => {
                    log::warn!("mod {}: {e}", package.id());
                    left -= 1;
                    Icon::Plain
                }
            };
        }
    }

    fn draw_icon(&self, ui: &mut Ui, at: usize, (x, y): (f32, f32)) {
        if let Some(Icon::At(part)) = self.icons.borrow().get(at) {
            ui.image(x, y, ICON, ICON, *part, WHITE);
            return;
        }
        // A plain tile with the name's first letter.
        ui.rect(x, y, ICON, ICON, rgb(style::token::MENU_SHADE));
        ui.rect(x + 1.0, y + 1.0, ICON - 2.0, ICON - 2.0, rgb(style::token::MENU));
        let letter = self.all.get(at).and_then(|m| m.name.chars().find(|c| c.is_alphanumeric()));
        let letter = letter.filter(|c| voxelcraft::font::allowed(*c)).unwrap_or('?').to_uppercase().to_string();
        let w = Ui::text_width(&letter) * 2.0;
        ui.text_scaled((x + (ICON - w) / 2.0).floor(), y + 9.0, &letter, DIM, 2.0);
    }
}

/// A mod's icon as the 64 x 64 pixels of an atlas cell, whatever its shape.
fn picture(m: &Mod) -> Result<Option<Vec<u8>>, String> {
    use voxelcraft::resource_pack::textures::{Image, decode_png};
    let Some(png) = listing::icon(m)? else { return Ok(None) };
    let image = decode_png(&png).map_err(|e| format!("its icon can't be read: {e}"))?;
    let side = image.w.max(image.h);
    let (left, top) = ((side - image.w) / 2, (side - image.h) / 2);
    let mut square = Image { w: side, h: side, px: vec![[0; 4]; side * side] };
    for (y, row) in image.px.chunks_exact(image.w).enumerate() {
        let start = (y + top) * side + left;
        square.px[start..start + image.w].copy_from_slice(row);
    }
    Ok(Some(square.resized(64, 64).px.concat()))
}

/// A mod's state in a few words, and the colour that goes with it.
fn state_text(m: &Listed, switches: &Switches, stopped: &[Stopped]) -> (String, Color) {
    match m.state(switches, stopped) {
        State::On => match m.warnings.len() {
            0 => ("On".into(), GREEN),
            1 => ("On, with a warning".into(), YELLOW),
            n => (format!("On, with {n} warnings"), YELLOW),
        },
        State::Off => ("Off".into(), DIM),
        State::TurnsOn => ("On after a restart".into(), YELLOW),
        State::TurnsOff => ("Off after a restart".into(), YELLOW),
        State::Refused => ("Not loaded".into(), RED),
        State::Stopped => ("Stopped".into(), RED),
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum ListId {
    Row(usize),
    OpenFolder,
    Done,
}

/// The list of mods.
#[derive(Default)]
pub(in crate::app) struct ModList {
    shared: OnceCell<Rc<Shared>>,
}

impl ModList {
    fn shared<H: OptionsHost>(&self, host: &H) -> &Rc<Shared> {
        self.shared.get_or_init(|| Shared::new(host))
    }

    /// The lines under the title: that a restart is needed, and what is
    /// wrong with the folder.
    fn notes(shared: &Shared, sw: f32) -> Vec<(String, Color)> {
        let mut out = Vec::new();
        if shared.switched() {
            out.push(("Restart the game to apply your changes.".to_owned(), YELLOW));
        }
        for warning in shared.warnings.iter().take(2) {
            let mut text = lines(warning, sw - 40.0);
            if text.len() > 2 {
                text.truncate(2);
                text[1] = fit(&format!("{}...", text[1]), sw - 40.0);
            }
            out.extend(text.into_iter().map(|l| (l, RED)));
        }
        out
    }

    fn list_rect(shared: &Shared, (sw, sh): Size) -> Rect {
        let top = match Self::notes(shared, sw).len() {
            0 => HEADER,
            n => 24.0 + n as f32 * LINE,
        };
        [((sw - ROW_W) / 2.0).floor(), top, ROW_W + 14.0, (sh - top - FOOTER).max(ROW_H + 8.0)]
    }

    /// What an empty list says.
    fn empty(shared: &Shared, sw: f32) -> Vec<(String, Color)> {
        let Some(dir) = &shared.dir else {
            let why = "The game was started without them.";
            return vec![("Mods are off".into(), WHITE), (why.into(), DIM)];
        };
        let mut out: Vec<(String, Color)> = vec![
            ("No mods yet".into(), WHITE),
            ("Put a mod's folder or .zip file here, then restart the game:".into(), DIM),
        ];
        out.extend(lines(&dir.to_string_lossy(), sw - 40.0).into_iter().map(|l| (l, WHITE)));
        out
    }
}

/// Shows the mods folder in the system's file browser, making it first.
fn open_folder<H: OptionsHost>(host: &mut H, dir: &Path) -> Step<H> {
    match std::fs::create_dir_all(dir) {
        Ok(()) => {
            host.open_folder(dir);
            Step::Stay
        }
        Err(e) => Step::push(Notice::new(
            "Couldn't open the mods folder",
            message(&format!("Could not create {}: {e}", dir.display())),
        )),
    }
}

/// Two footer buttons side by side, as Resource Packs has.
fn footer_y(sh: f32) -> f32 {
    (sh - FOOTER + (FOOTER - BUTTON_H) / 2.0).floor()
}

impl<H: OptionsHost> Screen<H> for ModList {
    type Id = ListId;

    fn title(&self, _: &H) -> String {
        "Mods".into()
    }

    fn widgets(&self, host: &H, size: Size) -> Vec<Widget<ListId>> {
        let shared = self.shared(host);
        let [x, top, ..] = Self::list_rect(shared, size);
        let row = |i| Widget::custom(ListId::Row(i), [x, top + 4.0 + i as f32 * ROW_H, ROW_W, ROW_H]).scrolling();
        let mut out: Vec<Widget<ListId>> = (0..shared.all.len()).map(row).collect();
        let (cx, y) = ((size.0 / 2.0).floor(), footer_y(size.1));
        out.extend([
            Widget::button(ListId::OpenFolder, [cx - 154.0, y, 150.0, BUTTON_H], "Open Mods Folder")
                .enabled(shared.dir.is_some()),
            Widget::button(ListId::Done, [cx + 4.0, y, 150.0, BUTTON_H], "Done"),
        ]);
        out
    }

    fn activate(&mut self, host: &mut H, id: ListId) -> Step<H> {
        let shared = self.shared(host).clone();
        match (id, &shared.dir) {
            (ListId::Row(at), _) => Step::push(ModDetails { shared: OnceCell::from(shared), at }),
            (ListId::OpenFolder, Some(dir)) => open_folder(host, dir),
            (ListId::OpenFolder, None) => Step::Stay,
            (ListId::Done, _) => Step::Pop,
        }
    }

    fn tick(&mut self, host: &mut H) -> Step<H> {
        self.shared(host).clone().load_icons(host);
        Step::Stay
    }

    fn list(&self, host: &H, size: Size) -> Option<Rect> {
        Some(Self::list_rect(self.shared(host), size))
    }

    fn scroll_step(&self) -> f32 {
        ROW_H / 2.0
    }

    fn title_y(&self, _: Size, _: f32) -> f32 {
        if self.shared.get().is_some_and(|s| s.switched() || !s.warnings.is_empty()) { 8.0 } else { 12.0 }
    }

    fn draw(&self, host: &H, ui: &mut Ui, size: Size, _: f32) {
        let shared = self.shared(host);
        let centred = |ui: &mut Ui, y: f32, (line, color): &(String, Color)| {
            ui.text(((size.0 - Ui::text_width(line)) / 2.0).floor(), y, line, *color);
        };
        for (i, note) in Self::notes(shared, size.0).iter().enumerate() {
            centred(ui, 21.0 + i as f32 * LINE, note);
        }
        if shared.all.is_empty() {
            let [_, top, ..] = Self::list_rect(shared, size);
            for (i, line) in Self::empty(shared, size.0).iter().enumerate() {
                centred(ui, top + 24.0 + i as f32 * 12.0, line);
            }
        }
    }

    fn draw_custom(&self, host: &H, ui: &mut Ui, id: ListId, rect: Rect, look: Look) {
        let (ListId::Row(at), shared) = (id, self.shared(host)) else { return };
        let Some(m) = shared.all.get(at) else { return };
        let [x, y, w, _] = rect;
        style::row(ui, rect, false, look.hovered, look.focused);
        shared.draw_icon(ui, at, (x + 2.0, y + 2.0));
        let text_x = x + 40.0;
        let room = x + w - 6.0 - text_x;
        let version = m.version.map(|v| format!(" {v}")).unwrap_or_default();
        let name = fit(&m.name, room - Ui::text_width(&version));
        ui.text(text_x, y + 4.0, &name, WHITE);
        ui.text(text_x + Ui::text_width(&name), y + 4.0, &version, DIM);
        let authors = m.authors();
        if !authors.is_empty() {
            ui.text(text_x, y + 14.0, &fit(&format!("by {authors}"), room), DIM);
        }
        let stopped = host.installed_mods().stopped();
        let (state, color) = state_text(m, &shared.switches.borrow(), &stopped);
        let why = match (&m.launch, m.state(&shared.switches.borrow(), &stopped)) {
            (Launch::Refused(reason), State::Refused) => format!(": {reason}"),
            (_, State::Stopped) => m.stops(&stopped).next().map(|r| format!(": {r}")).unwrap_or_default(),
            _ => String::new(),
        };
        let line = plain(&format!("{state}{why}"), limits::NAME_CHARS * 2);
        let line_y = if authors.is_empty() { 14.0 } else { 24.0 };
        ui.text(text_x, y + line_y, &fit(&line, room), color);
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum PageId {
    /// A part of the text, which takes the focus so that every input can
    /// scroll it.
    Part(usize),
    Switch,
    Homepage,
    Done,
}

/// A part of a mod's page.
#[derive(Clone, Debug, PartialEq)]
enum Part {
    /// The icon with the version, the authors and the state.
    Head,
    Heading(&'static str),
    /// Lines of a text, and whether it ends with them.
    Lines(Vec<String>, Color, bool),
}

impl Part {
    fn height(&self) -> f32 {
        match self {
            Part::Head => ICON + 4.0,
            Part::Heading(_) => 12.0,
            Part::Lines(lines, ..) => lines.len() as f32 * LINE,
        }
    }

    /// The room below it, none inside a text.
    fn gap(&self) -> f32 {
        if matches!(self, Part::Lines(_, _, false)) { 0.0 } else { 2.0 }
    }
}

/// A text in pieces short enough to scroll through one at a time.
fn pieces(text: &str, color: Color) -> Vec<Part> {
    let lines = lines(text, ROW_W - 8.0);
    let mut out: Vec<Part> = lines.chunks(STEP_LINES).map(|l| Part::Lines(l.to_vec(), color, false)).collect();
    if let Some(Part::Lines(_, _, ends)) = out.last_mut() {
        *ends = true;
    }
    out
}

/// One mod's page.
#[derive(Default)]
pub(in crate::app) struct ModDetails {
    shared: OnceCell<Rc<Shared>>,
    at: usize,
}

impl ModDetails {
    fn shared<H: OptionsHost>(&self, host: &H) -> &Rc<Shared> {
        self.shared.get_or_init(|| Shared::new(host))
    }

    fn listed<H: OptionsHost>(&self, host: &H) -> Option<&Listed> {
        self.shared(host).all.get(self.at)
    }

    fn list_rect((sw, sh): Size) -> Rect {
        [((sw - ROW_W) / 2.0).floor(), HEADER, ROW_W + 14.0, (sh - HEADER - FOOTER).max(ROW_H + 8.0)]
    }

    /// The page from top to bottom.
    fn parts<H: OptionsHost>(&self, host: &H) -> Vec<Part> {
        let shared = self.shared(host);
        let Some(m) = self.listed(host) else { return Vec::new() };
        let switches = shared.switches.borrow();
        let stopped = host.installed_mods().stopped();
        let mut out = vec![Part::Head];
        let mut text = |text: &str, color: Color| out.extend(pieces(text, color));
        if m.is_switched(&switches) {
            text("Restart the game to apply this.", YELLOW);
        }
        if let Launch::Refused(reason) = &m.launch {
            text(&format!("It wasn't loaded: {reason}"), RED);
        }
        for reason in m.stops(&stopped) {
            let reason = plain(reason, limits::REASON_CHARS);
            text(&format!("It was stopped: {reason}. It runs again when a world opens."), RED);
        }
        for warning in &m.warnings {
            text(warning, YELLOW);
        }
        let manifest = m.manifest.as_ref();
        let said = |s: Option<&String>, most| s.map(|s| plain(s, most)).filter(|s| !s.is_empty());
        if let Some(description) = said(manifest.map(|m| &m.description), limits::DESCRIPTION_CHARS) {
            text(&description, WHITE);
        }
        let mut section = |heading: &'static str, entries: Vec<(String, Color)>| {
            if entries.is_empty() {
                return;
            }
            out.push(Part::Heading(heading));
            out.extend(entries.iter().flat_map(|(entry, color)| pieces(entry, *color)));
        };
        if m.package.is_some() {
            section("Adds", vec![(adds(m), WHITE)]);
        }
        let needs = m.needs(&shared.all, &switches);
        section("Needs", needs.into_iter().map(|n| (n.text, if n.met { WHITE } else { RED })).collect());
        let by = m.needed_by(&shared.all, &switches);
        section("Needed by", if by.is_empty() { Vec::new() } else { vec![(by.join(", "), WHITE)] });
        let mut about = Vec::new();
        about.extend(said(manifest.map(|m| &m.license), limits::NAME_CHARS).map(|l| format!("License: {l}")));
        about.extend(said(manifest.map(|m| &m.homepage), limits::DESCRIPTION_CHARS).map(|h| format!("Homepage: {h}")));
        about.extend(m.id.as_ref().map(|id| format!("ID: {id}")));
        about.push(format!("File: {}", m.file));
        section("About", about.into_iter().map(|l| (l, DIM)).collect());
        out
    }

    /// Asks first when the change leaves a mod without one it needs.
    fn switch<H: OptionsHost>(&self, host: &H) -> Step<H> {
        let shared = self.shared(host).clone();
        let Some(m) = shared.all.get(self.at) else { return Step::Stay };
        let Some(id) = m.id.clone() else { return Step::Stay };
        let on = !m.is_on(&shared.switches.borrow());
        let name = plain(&m.name, 28);
        let (label, warning) = if on {
            let needs = m.needs(&shared.all, &shared.switches.borrow());
            let missing: Vec<String> = needs.into_iter().filter(|n| !n.met).map(|n| n.text).collect();
            let text =
                (!missing.is_empty()).then(|| format!("It won't load without what it needs: {}.", names(&missing)));
            ("Turn On", text)
        } else {
            let by = m.needed_by(&shared.all, &shared.switches.borrow());
            let need = if by.len() == 1 { "needs" } else { "need" };
            let text = (!by.is_empty()).then(|| format!("{} {need} it and won't load without it.", names(&by)));
            ("Turn Off", text)
        };
        let Some(warning) = warning else { return write_switch(&shared, &id, on) };
        let title = format!("{label} {name}?");
        Step::push(Confirm::new(title, message(&warning), label, move |_| write_switch(&shared, &id, on)))
    }
}

/// Writes the switch to `mods.json`, read again first in case another
/// window changed it. If it can't be written the player is told why, and
/// nothing changes.
fn write_switch<H: OptionsHost>(shared: &Shared, id: &str, on: bool) -> Step<H> {
    let Some(dir) = &shared.dir else { return Step::Stay };
    let mut switches = Switches::load(dir);
    match switches.set(id, on) {
        Ok(()) => {
            shared.switches.replace(switches);
            Step::Stay
        }
        Err(e) => {
            log::error!("couldn't turn the mod {id} {}: {e}", if on { "on" } else { "off" });
            let mut text = message(&format!("{e}."));
            text.push("Nothing was changed.".into());
            Step::push(Notice::new("Couldn't change the mod", text))
        }
    }
}

/// "3 blocks, 1 item, server code", or "Server code" alone.
fn adds(m: &Listed) -> String {
    let adds = m.adds();
    let count = |n: usize, what: &str| match n {
        0 => None,
        1 => Some(format!("1 {what}")),
        n => Some(format!("{n} {what}s")),
    };
    let has = |there: bool, what: &str| there.then(|| what.to_owned());
    let all = [
        count(adds.blocks, "block"),
        count(adds.items, "item"),
        count(adds.mobs, "mob"),
        has(adds.server, "server code"),
        has(adds.client, "client code"),
        has(adds.data, "data"),
        has(adds.assets, "assets"),
    ];
    let all: Vec<String> = all.into_iter().flatten().collect();
    if all.is_empty() { "Nothing".into() } else { listing::capital(&all.join(", ")) }
}

impl<H: OptionsHost> Screen<H> for ModDetails {
    type Id = PageId;

    fn title(&self, _: &H) -> String {
        // Drawn by `draw`, which knows how much room there is.
        String::new()
    }

    fn widgets(&self, host: &H, size: Size) -> Vec<Widget<PageId>> {
        let [x, top, ..] = Self::list_rect(size);
        let mut y = top + 4.0;
        let mut out = Vec::new();
        for (i, part) in self.parts(host).into_iter().enumerate() {
            let heading = matches!(part, Part::Heading(_));
            y += if heading { 6.0 } else { 0.0 };
            let rect = [x + 4.0, y, ROW_W - 8.0, part.height()];
            y += part.height() + part.gap();
            out.push(match part {
                Part::Heading(text) => Widget::heading(PageId::Part(i), rect, text).scrolling(),
                _ => Widget::custom(PageId::Part(i), rect).scrolling(),
            });
        }
        let y = footer_y(size.1);
        let on = self.listed(host).is_none_or(|m| m.is_on(&self.shared(host).switches.borrow()));
        let known = self.listed(host).is_some_and(|m| m.id.is_some());
        let mut switch =
            Widget::button(PageId::Switch, [0.0; 4], if on { "Turn Off" } else { "Turn On" }).enabled(known);
        if !known {
            switch =
                switch.tooltip("Its mod.json can't be read, so it can't be turned off. Take it out of the folder.");
        }
        let mut buttons = vec![switch];
        if self.listed(host).is_some_and(|m| m.homepage().is_some()) {
            let links = host.settings().chat_links;
            let button = Widget::button(PageId::Homepage, [0.0; 4], "Homepage").enabled(links);
            buttons.push(if links { button } else { button.tooltip("Web Links is off in Chat Settings.") });
        }
        buttons.push(Widget::button(PageId::Done, [0.0; 4], "Done"));
        let n = buttons.len() as f32;
        let w = ((ROW_W - 2.0 - (n - 1.0) * 8.0) / n).floor().min(150.0);
        let left = ((size.0 - n * w - (n - 1.0) * 8.0) / 2.0).floor();
        for (i, mut button) in buttons.into_iter().enumerate() {
            button.rect = [left + i as f32 * (w + 8.0), y, w, BUTTON_H];
            out.push(button);
        }
        out
    }

    fn activate(&mut self, host: &mut H, id: PageId) -> Step<H> {
        match id {
            PageId::Part(_) => Step::Stay,
            PageId::Switch => self.switch(host),
            PageId::Homepage => match self.listed(host).and_then(Listed::homepage) {
                Some(url) => Step::push(LinkConfirm::new(url.to_owned(), || Step::Stay)),
                None => Step::Stay,
            },
            PageId::Done => Step::Pop,
        }
    }

    fn tick(&mut self, host: &mut H) -> Step<H> {
        self.shared(host).clone().load_icons(host);
        Step::Stay
    }

    fn list(&self, _: &H, size: Size) -> Option<Rect> {
        Some(Self::list_rect(size))
    }

    fn scroll_step(&self) -> f32 {
        2.0 * LINE
    }

    /// Not the switch, so pressing the button that opened the page twice
    /// changes nothing.
    fn initial_focus(&self) -> Option<PageId> {
        Some(PageId::Done)
    }

    fn draw(&self, host: &H, ui: &mut Ui, (sw, _): Size, _: f32) {
        let name = self.listed(host).map_or("", |m| m.name.as_str());
        let name = fit(name, sw - 20.0);
        ui.text(((sw - Ui::text_width(&name)) / 2.0).floor(), 12.0, &name, WHITE);
    }

    fn draw_custom(&self, host: &H, ui: &mut Ui, id: PageId, [x, y, w, h]: Rect, look: Look) {
        let PageId::Part(i) = id else { return };
        if look.focused {
            ui.rect(x - 5.0, y - 1.0, 1.0, h + 1.0, rgb(style::token::TEXT));
        }
        match self.parts(host).get(i) {
            Some(Part::Head) => {
                let (shared, Some(m)) = (self.shared(host), self.listed(host)) else { return };
                shared.draw_icon(ui, self.at, (x, y));
                let room = w - ICON - 8.0;
                let version = m.version.map_or("Unknown version".to_owned(), |v| format!("Version {v}"));
                let authors = m.authors();
                let (state, color) = state_text(m, &shared.switches.borrow(), &host.installed_mods().stopped());
                let mut at = y + if authors.is_empty() { 7.0 } else { 2.0 };
                let by = (!authors.is_empty()).then(|| (format!("by {authors}"), DIM));
                for (line, color) in [Some((version, DIM)), by, Some((state, color))].into_iter().flatten() {
                    ui.text(x + ICON + 8.0, at, &fit(&line, room), color);
                    at += LINE;
                }
            }
            Some(Part::Lines(lines, color, _)) => {
                for (i, line) in lines.iter().enumerate() {
                    ui.text(x, y + i as f32 * LINE, line, *color);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
