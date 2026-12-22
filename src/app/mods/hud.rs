//! v1.13 Track 10: draws the HUDs of mods' client code
//! ([`voxelcraft::mods::ops::hud`]). The mod isn't asked: after each client
//! tick the window takes the lists that changed, and each view keeps the
//! vertices it made of them, so a HUD that stays the same is copied and
//! nothing else.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use voxelcraft::font::LINE_HEIGHT;
use voxelcraft::mods::ops::hud::{Argb, Bar, Element, Frame, Hud, Image, Item, List, TextBox, Toward, shown_to};
use voxelcraft::mods::{Mods, limits};
use voxelcraft::resource_pack::{Stack, textures};
use voxelcraft::text::Text;

use crate::app::Game;
use crate::app::hud::{draw_decorations, draw_model};
use crate::app::keys::Bindings;
use crate::app::resource_packs::Packs;
use crate::item::Dial;
use crate::render::Renderer;
use crate::render::ui::{Color, ImageRect, MOD_IMAGES, Ui, UiVertex, rgb};

/// The lists of one mod, as they were when the last tick ended.
struct Shown {
    id: String,
    revision: u64,
    lists: Vec<Arc<List>>,
}

/// The HUDs of all mods in this window.
#[derive(Default)]
pub(in crate::app) struct ModHud {
    mods: Vec<Shown>,
    /// Changes whenever the lists of one do.
    revision: u64,
    pictures: Pictures,
    /// What each seat's view last drew.
    views: RefCell<Vec<View>>,
    /// The mods the log already says draw too much.
    warned: RefCell<HashSet<String>>,
}

/// What a list's vertices depend on besides the list.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    /// The view in physical pixels, and those in a GUI pixel.
    size: (f32, f32),
    scale: f32,
    /// `keybind` components show these.
    keys: Bindings,
    /// Which pictures were loaded.
    pictures: u64,
}

struct View {
    /// The player's name.
    seat: String,
    look: Look,
    revision: u64,
    parts: Vec<Part>,
}

/// A list as one view draws it.
struct Part {
    /// Its mod, in [`ModHud::mods`].
    owner: usize,
    list: Arc<List>,
    verts: Vec<UiVertex>,
    load: Load,
    /// Something in it moves by itself (a compass, a glint, obfuscated
    /// text), so it is made again for every frame.
    live: bool,
}

/// What drawing something costs.
#[derive(Clone, Copy, Default)]
struct Load {
    quads: usize,
    /// How many times over it covers the view.
    cover: f32,
}

impl Load {
    fn plus(self, o: Load) -> Load {
        Load { quads: self.quads + o.quads, cover: self.cover + o.cover }
    }
}

impl ModHud {
    /// Takes over what the mods' HUDs are now. `here` tells who still sits
    /// at this window: the lists for anyone else go.
    pub fn sync(&mut self, mods: &Mods, here: impl Fn(&str) -> bool) {
        let mut before = std::mem::take(&mut self.mods);
        let (count, mut changed) = (before.len(), false);
        mods.each_me(|me| {
            if me.ext.peek::<Hud>().is_none() {
                return;
            }
            let hud = me.ext.get::<Hud>();
            hud.keep_seats(&here);
            if hud.lists().is_empty() {
                return;
            }
            let (id, revision) = (me.id().to_owned(), me.ext.get::<Hud>().revision());
            let same = before.iter().position(|s| s.id == id && s.revision == revision);
            changed |= same.is_none();
            self.mods.push(match same {
                Some(i) => before.remove(i),
                None => Shown { id, revision, lists: me.ext.get::<Hud>().lists().to_vec() },
            });
        });
        if changed || self.mods.len() != count {
            self.revision += 1;
            self.pictures.unread = true;
        }
        self.views.get_mut().retain(|v| here(&v.seat));
    }

    /// The world closed.
    pub fn clear(&mut self) {
        *self = ModHud { pictures: std::mem::take(&mut self.pictures), ..ModHud::default() };
    }

    /// Reads some of the pictures the lists name that aren't known yet.
    pub fn load_pictures(&mut self, packs: &Packs, renderer: Option<&mut Renderer>) {
        let images = self.mods.iter().flat_map(|m| &m.lists).flat_map(|l| &l.elements).filter_map(|e| match e {
            Element::Image(i) => Some(&i.texture),
            _ => None,
        });
        self.pictures.load(images, packs, renderer);
    }

    /// Draws them over what `ui` holds, for the view of the player `seat`.
    pub fn draw(&self, ui: &mut Ui, seat: &str, keys: Bindings, dial: Dial) {
        if self.mods.is_empty() {
            return;
        }
        let look = Look { size: (ui.width, ui.height), scale: ui.scale, keys, pictures: self.pictures.epoch };
        let mut views = self.views.borrow_mut();
        let at = views.iter().position(|v| v.seat == seat).unwrap_or_else(|| {
            views.push(View { seat: seat.to_owned(), look, revision: 0, parts: Vec::new() });
            views.len() - 1
        });
        let view = &mut views[at];
        if view.revision != self.revision || view.look != look {
            let same = view.look == look;
            let mut old = std::mem::take(&mut view.parts);
            for (owner, m) in self.mods.iter().enumerate() {
                for list in shown_to(&m.lists, seat) {
                    let made = old.iter().position(|p| same && Arc::ptr_eq(&p.list, list));
                    view.parts.push(match made {
                        Some(i) => Part { owner, ..old.swap_remove(i) },
                        None => {
                            let mut part = Part::new(owner, list.clone());
                            part.make(&look, &self.pictures, dial);
                            part
                        }
                    });
                }
            }
            (view.look, view.revision) = (look, self.revision);
        }
        let (mut all, mut of_mod, mut owner) = (Load::default(), Load::default(), usize::MAX);
        for part in &mut view.parts {
            if part.live {
                part.make(&look, &self.pictures, dial);
            }
            if part.owner != owner {
                (owner, of_mod) = (part.owner, Load::default());
            }
            let (mods, together) = (of_mod.plus(part.load), all.plus(part.load));
            if mods.quads > limits::HUD_QUADS
                || mods.cover > limits::HUD_COVER
                || together.quads > limits::HUD_QUADS_ALL
                || together.cover > limits::HUD_COVER_ALL
            {
                self.warn_of_too_much(owner, &part.list.id);
                continue;
            }
            (of_mod, all) = (mods, together);
            ui.verts.extend_from_slice(&part.verts);
        }
    }

    fn warn_of_too_much(&self, owner: usize, list: &str) {
        let Some(m) = self.mods.get(owner) else { return };
        let mut warned = self.warned.borrow_mut();
        if !warned.contains(&m.id) {
            warned.insert(m.id.clone());
            log::warn!(target: "voxelcraft::mods", "[{}] its HUD is too much to draw; \"{list}\" is left out", m.id);
        }
    }
}

fn rgba(color: Argb) -> Color {
    let [a, r, g, b] = color.to_be_bytes().map(|v| f32::from(v) / 255.0);
    [r, g, b, a]
}

/// The doubled area of a triangle in the view, whose own is 8.
fn doubled_area(t: &[UiVertex; 3]) -> f32 {
    let [a, b, c] = [0, 1, 2].map(|i| t[i].pos.map(|v| v.clamp(-1.0, 1.0)));
    ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs()
}

/// Whether a triangle lies past one of the view's edges.
fn outside(t: &[UiVertex; 3]) -> bool {
    [0, 1].iter().any(|i| t.iter().all(|v| v.pos[*i] <= -1.0) || t.iter().all(|v| v.pos[*i] >= 1.0))
}

impl Part {
    fn new(owner: usize, list: Arc<List>) -> Part {
        Part { owner, list, verts: Vec::new(), load: Load::default(), live: false }
    }

    /// Makes the vertices.
    fn make(&mut self, look: &Look, pictures: &Pictures, dial: Dial) {
        let mut ui = Ui {
            verts: std::mem::take(&mut self.verts),
            portrait: None,
            width: look.size.0,
            height: look.size.1,
            scale: look.scale,
        };
        ui.verts.clear();
        self.live = false;
        let lines = self.list.elements.iter().map(|e| match e {
            Element::Text(t) => t.lines(),
            _ => Vec::new(),
        });
        let lines: Vec<Vec<Text>> = lines.collect();
        let [x, y] = self.list.origin(ui.size(), &lines);
        for (e, lines) in self.list.elements.iter().zip(&lines) {
            // Too much already: `draw` leaves the list out.
            if ui.verts.len() > 6 * limits::HUD_QUADS {
                break;
            }
            match e {
                Element::Rect(f) => frame(&mut ui, x, y, f, |ui, r| fill(ui, r, f.color)),
                Element::Bar(b) => bar(&mut ui, x, y, b),
                Element::Text(t) => self.live |= text(&mut ui, x, y, t, lines),
                Element::Item(i) => self.live |= item(&mut ui, x, y, i, dial),
                Element::Image(i) => image(&mut ui, x, y, i, pictures.known.get(&i.texture)),
            }
        }
        let mut kept = 0;
        let mut area = 0.0;
        for t in 0..ui.verts.len() / 3 {
            let triangle = [ui.verts[3 * t], ui.verts[3 * t + 1], ui.verts[3 * t + 2]];
            if !outside(&triangle) {
                area += doubled_area(&triangle);
                ui.verts[kept..kept + 3].copy_from_slice(&triangle);
                kept += 3;
            }
        }
        self.load = Load { quads: ui.verts.len().div_ceil(6), cover: area / 8.0 };
        ui.verts.truncate(kept);
        self.verts = ui.verts;
    }
}

/// A rectangle as its left, top, right and bottom edge.
type Edges = [f32; 4];

fn fill(ui: &mut Ui, [x0, y0, x1, y1]: Edges, color: Argb) {
    if x1 > x0 && y1 > y0 && color >> 24 != 0 {
        ui.rect(x0, y0, x1 - x0, y1 - y0, rgba(color));
    }
}

/// A frame's border, and what is inside it by `inside`. Nothing overlaps, so
/// that see-through colours stay as they are.
fn frame(ui: &mut Ui, x: f32, y: f32, f: &Frame, inside: impl FnOnce(&mut Ui, Edges)) {
    let [x0, y0] = [x + f.at[0], y + f.at[1]];
    let [x1, y1] = [x0 + f.size[0], y0 + f.size[1]];
    let b = if f.border >> 24 == 0 { 0.0 } else { f.border_width.min(f.size[0] / 2.0).min(f.size[1] / 2.0) };
    if b > 0.0 {
        fill(ui, [x0, y0, x1, y0 + b], f.border);
        fill(ui, [x0, y1 - b, x1, y1], f.border);
        fill(ui, [x0, y0 + b, x0 + b, y1 - b], f.border);
        fill(ui, [x1 - b, y0 + b, x1, y1 - b], f.border);
    }
    inside(ui, [x0 + b, y0 + b, x1 - b, y1 - b]);
}

fn bar(ui: &mut Ui, x: f32, y: f32, b: &Bar) {
    frame(ui, x, y, &b.back, |ui, [x0, y0, x1, y1]| {
        let (across, down) = ((x1 - x0) * b.value, (y1 - y0) * b.value);
        let (full, empty) = match b.toward {
            Toward::Right => ([x0, y0, x0 + across, y1], [x0 + across, y0, x1, y1]),
            Toward::Left => ([x1 - across, y0, x1, y1], [x0, y0, x1 - across, y1]),
            Toward::Up => ([x0, y1 - down, x1, y1], [x0, y0, x1, y1 - down]),
            Toward::Down => ([x0, y0, x1, y0 + down], [x0, y0 + down, x1, y1]),
        };
        fill(ui, empty, b.back.color);
        fill(ui, full, b.color);
    });
}

/// Whether it moves by itself.
fn text(ui: &mut Ui, x: f32, y: f32, t: &TextBox, lines: &[Text]) -> bool {
    let (color, height) = (rgba(t.color), LINE_HEIGHT as f32 * t.scale);
    for (i, line) in lines.iter().enumerate() {
        let top = y + t.at[1] + i as f32 * height;
        // The lines out of view cost nothing.
        if top + 2.0 * height < 0.0 || top - height > ui.size().1 {
            continue;
        }
        let left = x + t.at[0] - t.shift(voxelcraft::text::width(line) as f32 * t.scale);
        ui.styled_with(left, top, line, color, t.shadow, t.scale);
    }
    lines.iter().any(|l| l.spans().any(|s| s.style.is_obfuscated()))
}

/// Whether it moves by itself.
fn item(ui: &mut Ui, x: f32, y: f32, i: &Item, dial: Dial) -> bool {
    let scale = ui.scale;
    ui.scale *= i.scale;
    // The slot around it starts a pixel up and left.
    let [x, y] = [(x + i.at[0]) / i.scale - 1.0, (y + i.at[1]) / i.scale - 1.0];
    draw_model(ui, x, y, i.stack, dial);
    if i.decorations {
        draw_decorations(ui, x, y, i.stack, true);
    }
    ui.scale = scale;
    i.stack.has_foil() || i.stack.item.dial_layer(dial.for_stack(&i.stack)).is_some()
}

fn image(ui: &mut Ui, x: f32, y: f32, i: &Image, picture: Option<&Picture>) {
    let ([x0, y0], [w, h], color) = ([x + i.at[0], y + i.at[1]], i.size, rgba(i.color));
    if w <= 0.0 || h <= 0.0 || color[3] == 0.0 {
        return;
    }
    // Where the part is in a picture this large.
    let part = |[w, h]: [f32; 2]| {
        let [px, py, pw, ph] = i.part.unwrap_or([0.0, 0.0, w, h]);
        let (px, py) = (px.min(w), py.min(h));
        let part = [px, py, pw.min(w - px), ph.min(h - py)];
        (part[2] > 0.0 && part[3] > 0.0).then_some(part)
    };
    match picture {
        // Not read yet.
        None => {}
        Some(Picture::Missing) => {
            // Java's missing texture.
            let (w, h) = (w / 2.0, h / 2.0);
            for (across, down) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                let [r, g, b, _] = rgb(if across == down { 0 } else { 0xF8_00F8 });
                ui.rect(x0 + across * w, y0 + down * h, w, h, [r, g, b, color[3]]);
            }
        }
        Some(Picture::Layer(layer)) => {
            let side = textures::LAYER as f32;
            let Some([px, py, pw, ph]) = part([side; 2]) else { return };
            let (u0, v0, u1, v1) = (px / side, py / side, (px + pw) / side, (py + ph) / side);
            ui.quad(
                [[x0, y0], [x0 + w, y0], [x0 + w, y0 + h], [x0, y0 + h]],
                [[u0, v0], [u1, v0], [u1, v1], [u0, v1]],
                f32::from(*layer),
                color,
            );
        }
        Some(Picture::At { rect, size }) => {
            let Some([px, py, pw, ph]) = part(*size) else { return };
            let (kx, ky) = (rect.w as f32 / size[0], rect.h as f32 / size[1]);
            let part = [rect.x as f32 + px * kx, rect.y as f32 + py * ky, pw * kx, ph * ky];
            ui.image(x0, y0, w, h, part, color);
        }
    }
}

/// A texture a HUD named.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Picture {
    /// One of the game's own, in the texture array.
    Layer(u16),
    /// In the image atlas, with its own size.
    At {
        rect: ImageRect,
        size: [f32; 2],
    },
    Missing,
}

/// The longest side a picture keeps in the atlas; a larger one is shrunk.
const KEPT_SIDE: usize = 320;
/// The pixels decoded in one tick, unless a single picture has more.
const PIXELS_A_TICK: usize = 1 << 18;
/// The ticks between two times that everything is read again to make room.
const TICKS_TO_MAKE_ROOM: u32 = 20;

/// The pictures of mods' HUDs, by texture id.
#[derive(Default)]
struct Pictures {
    known: HashMap<Arc<str>, Picture>,
    /// Changes whenever one is added or they all go.
    epoch: u64,
    /// The lists or the packs changed since all of them were known.
    unread: bool,
    /// Which apply of the packs they are from, and the packs opened to read.
    applied: u32,
    packs: Option<Stack>,
    shelves: Vec<Shelf>,
    /// A picture waits for the room of others, or was left out for want of
    /// some; and the ticks until everything may be read again.
    full: bool,
    crowded: bool,
    wait: u32,
    lines: u32,
}

impl Pictures {
    fn load<'a>(
        &mut self,
        wanted: impl Iterator<Item = &'a Arc<str>> + Clone,
        packs: &Packs,
        mut renderer: Option<&mut Renderer>,
    ) {
        self.wait = self.wait.saturating_sub(1);
        if self.applied != packs.generation() {
            self.applied = packs.generation();
            self.packs = None;
            self.forget();
        }
        if !self.unread {
            return;
        }
        // Pictures that no list shows any more make room for others.
        let spare = |known: &HashMap<Arc<str>, Picture>| {
            let used: HashSet<&Arc<str>> = wanted.clone().collect();
            known.keys().any(|k| !used.contains(k))
        };
        self.full |= self.crowded && spare(&self.known);
        if self.full {
            if self.wait > 0 {
                return;
            }
            self.wait = TICKS_TO_MAKE_ROOM;
            self.forget();
        }
        let (mut loads, mut pixels) = (limits::HUD_IMAGE_LOADS, PIXELS_A_TICK);
        for id in wanted.clone() {
            if self.known.contains_key(id) {
                continue;
            }
            if loads == 0 || pixels == 0 {
                return;
            }
            loads -= 1;
            let stack = self.packs.get_or_insert_with(|| Stack::open(&packs.repo));
            let picture = match read(stack, id) {
                Ok(Read::Layer(layer)) => Picture::Layer(layer),
                Ok(Read::Image(image)) => {
                    pixels = pixels.saturating_sub(image.w * image.h);
                    let size = [image.w as f32, image.h as f32];
                    let small = shrunk(image);
                    match place(&mut self.shelves, small.w as u32, small.h as u32) {
                        Some(rect) => {
                            if let Some(r) = renderer.as_deref_mut() {
                                r.upload_ui_image(rect, small.px.as_flattened());
                            }
                            Picture::At { rect, size }
                        }
                        None => {
                            if spare(&self.known) {
                                self.full = true;
                                return;
                            }
                            self.crowded = true;
                            self.warn(id, "there is no room for more pictures");
                            Picture::Missing
                        }
                    }
                }
                Err(why) => {
                    self.warn(id, &why);
                    Picture::Missing
                }
            };
            self.known.insert(id.clone(), picture);
            self.epoch += 1;
        }
        self.unread = false;
        if self.known.len() > 2 * limits::HUD_ELEMENTS_ALL {
            self.forget();
        }
    }

    fn forget(&mut self) {
        self.known.clear();
        self.shelves.clear();
        // The mods' pictures are read again, which they have a limit for.
        if let Some(packs) = &self.packs {
            packs.refill();
        }
        (self.full, self.crowded) = (false, false);
        self.epoch += 1;
        self.unread = true;
    }

    fn warn(&mut self, id: &str, why: &str) {
        self.lines += 1;
        if self.lines <= limits::LOG_LINES {
            log::warn!(target: "voxelcraft::mods", "the texture {id} of a mod's HUD can't be shown: {why}");
        }
    }
}

enum Read {
    Layer(u16),
    Image(textures::Image),
}

/// The texture `id`, as a resource pack's or the game's own.
fn read(stack: &Stack, id: &str) -> Result<Read, String> {
    let (space, path) = id.split_once(':').ok_or("it has no namespace")?;
    // The game's own art, with the packs' over it.
    if space == "minecraft"
        && let Some(own) = textures::map().textures.get(path)
        && let Some(layer) = own.targets.iter().find_map(|t| match t {
            textures::Target::Layer(layer) => Some(*layer),
            textures::Target::Entity(_) => None,
        })
    {
        return Ok(Read::Layer(layer));
    }
    let file = format!("textures/{path}.png");
    let bytes = stack.get_pack_file(space, &file).ok_or("there is no such file")?;
    // The size comes first in the file: one that is too large isn't read.
    let side = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let (w, h) = side(16).zip(side(20)).ok_or("it isn't a PNG")?;
    let most = limits::HUD_IMAGE_SIDE;
    if w > most || h > most {
        return Err(format!("it is {w} x {h} pixels, more than {most} x {most}"));
    }
    let image = textures::decode_png(&bytes)?;
    Ok(Read::Image(image.first_frame(stack.get_pack_file(space, &format!("{file}.mcmeta")).as_deref())))
}

fn shrunk(image: textures::Image) -> textures::Image {
    let by = image.w.max(image.h).div_ceil(KEPT_SIDE).max(1);
    if by == 1 { image } else { image.resized((image.w / by).max(1), (image.h / by).max(1)) }
}

/// A row of pictures in the atlas.
struct Shelf {
    y: u32,
    h: u32,
    /// Its free end.
    x: u32,
    end: u32,
}

/// Finds room for a picture: on the lowest shelf that it doesn't waste much
/// of, else on a new one, else on any.
fn place(shelves: &mut Vec<Shelf>, w: u32, h: u32) -> Option<ImageRect> {
    let fits = |s: &Shelf, most: u32| s.end - s.x >= w && (h..=most).contains(&s.h);
    let lowest = |shelves: &[Shelf], most: u32| {
        (0..shelves.len()).filter(|i| fits(&shelves[*i], most)).min_by_key(|i| shelves[*i].h)
    };
    let new = |shelves: &mut Vec<Shelf>| {
        let area = MOD_IMAGES.iter().find_map(|a| {
            let ours = |s: &&Shelf| (a.y..a.y + a.h).contains(&s.y);
            let y = shelves.iter().filter(ours).map(|s| s.y + s.h).max().unwrap_or(a.y);
            (w <= a.w && y + h <= a.y + a.h).then_some((y, a))
        });
        let (y, a) = area?;
        shelves.push(Shelf { y, h, x: a.x, end: a.x + a.w });
        Some(shelves.len() - 1)
    };
    let at = lowest(shelves, h + h / 2).or_else(|| new(shelves)).or_else(|| lowest(shelves, u32::MAX))?;
    let shelf = &mut shelves[at];
    let rect = ImageRect { x: shelf.x, y: shelf.y, w, h };
    shelf.x += w;
    Some(rect)
}

impl Game {
    /// Draws the mods' HUDs in the view of `seat`, unless F1 hides them.
    pub(in crate::app) fn mods_hud_ui(&self, ui: &mut Ui, seat: &str, dial: impl FnOnce() -> Dial) {
        if self.show_hud && !self.mods.hud.mods.is_empty() {
            self.mods.hud.draw(ui, seat, self.settings.keys, dial());
        }
    }
}
