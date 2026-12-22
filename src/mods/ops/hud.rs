//! `hud`: what client code shows over the game. A mod sets named lists of
//! elements; the game keeps them and draws them each frame
//! (`src/app/mods/hud.rs`) without asking the mod.
//!
//! A list is for every seat of the window, later ones too, or for one
//! ([`client`](super::client) says what a seat is). A seat that has a list
//! of its own with the same id shows that one instead.

use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, PoisonError};

use super::client::named_seat;
use super::prelude::*;
use crate::inventory::Stack;
use crate::mods::storage::json_len;
use crate::mods::{limits, values};
use crate::text::{self, Text};

pub static GROUP: Group =
    Group { name: "hud", ops: &[op("set", set).client(), op("remove", remove).client(), op("clear", clear).client()] };

/// The corner, edge or middle of the view a list hangs from: 0, 1 or 2 from
/// the left and from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Anchor {
    pub across: u8,
    pub down: u8,
}

impl Anchor {
    pub const NAMES: [&'static str; 9] =
        ["top_left", "top", "top_right", "left", "center", "right", "bottom_left", "bottom", "bottom_right"];

    pub fn parse(name: &str) -> Option<Anchor> {
        let at = Self::NAMES.iter().position(|n| *n == name)? as u8;
        Some(Anchor { across: at % 3, down: at / 3 })
    }
}

/// A colour as `0xAARRGGBB`.
pub type Argb = u32;

/// One thing to draw, in GUI pixels from its list's top left corner, in the
/// order they are listed.
#[derive(Clone, Debug, PartialEq)]
pub enum Element {
    Rect(Frame),
    Text(TextBox),
    Item(Item),
    Image(Image),
    Bar(Bar),
}

/// A rectangle with an optional border inside its edges.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub at: [f32; 2],
    pub size: [f32; 2],
    pub color: Argb,
    pub border: Argb,
    pub border_width: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextBox {
    /// The top of the first line, and its left end, middle or right end.
    pub at: [f32; 2],
    pub text: Text,
    pub color: Argb,
    pub shadow: bool,
    pub align: Align,
    pub scale: f32,
    /// The widest a line gets, before [`TextBox::scale`].
    pub wrap: Option<i32>,
}

impl TextBox {
    /// The text in lines, with the keys the player has bound now.
    pub fn lines(&self) -> Vec<Text> {
        text::wrap(&self.text.with_keys(text::key_name), self.wrap.unwrap_or(i32::MAX))
    }

    /// The room these lines take.
    pub fn size(&self, lines: &[Text]) -> [f32; 2] {
        let widest = lines.iter().map(text::width).max().unwrap_or(0);
        [widest as f32 * self.scale, (lines.len() as i32 * crate::font::LINE_HEIGHT) as f32 * self.scale]
    }

    /// How far left of [`TextBox::at`] a line this wide starts.
    pub fn shift(&self, width: f32) -> f32 {
        match self.align {
            Align::Left => 0.0,
            Align::Center => (width / 2.0).floor(),
            Align::Right => width,
        }
    }
}

/// An item as in a slot, 16 pixels wide before [`Item::scale`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item {
    pub at: [f32; 2],
    pub stack: Stack,
    pub scale: f32,
    /// With its count and its damage bar.
    pub decorations: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub at: [f32; 2],
    pub size: [f32; 2],
    /// `namespace:path`, without `textures/` and `.png`.
    pub texture: Arc<str>,
    /// The part to show (x, y, width, height) in the picture's pixels.
    pub part: Option<[f32; 4]>,
    pub color: Argb,
}

/// Which way a bar fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toward {
    Right,
    Left,
    Up,
    Down,
}

/// A rectangle filled part of the way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bar {
    /// The whole of it, in the colour of its empty part.
    pub back: Frame,
    pub color: Argb,
    /// 0 to 1.
    pub value: f32,
    pub toward: Toward,
}

impl Element {
    /// Its left, top, right and bottom edge. `lines` are a text's.
    pub fn edges(&self, lines: &[Text]) -> [f32; 4] {
        let (at, size) = match self {
            Element::Rect(b) => (b.at, b.size),
            Element::Bar(b) => (b.back.at, b.back.size),
            Element::Image(i) => (i.at, i.size),
            Element::Item(i) => (i.at, [16.0 * i.scale; 2]),
            Element::Text(t) => {
                let size = t.size(lines);
                ([t.at[0] - t.shift(size[0]), t.at[1]], size)
            }
        };
        [at[0], at[1], at[0] + size[0], at[1] + size[1]]
    }
}

/// A list of elements a mod set.
#[derive(Clone, Debug, PartialEq)]
pub struct List {
    pub id: String,
    /// The player it is for; every seat's without one.
    pub seat: Option<String>,
    pub anchor: Anchor,
    /// How far from the anchor's edges inward (from the middle right and
    /// down).
    pub offset: [f32; 2],
    /// The box that is placed; around the elements where it isn't given.
    pub size: [Option<f32>; 2],
    pub elements: Vec<Element>,
}

impl List {
    /// Where its (0, 0) is in a view of this size. `lines` has the lines of
    /// each element that is a text.
    pub fn origin(&self, view: (f32, f32), lines: &[Vec<Text>]) -> [f32; 2] {
        // From the corner to the far end of everything.
        let mut hull = [0.0f32; 4];
        for (e, lines) in self.elements.iter().zip(lines) {
            let [x0, y0, x1, y1] = e.edges(lines);
            hull = [hull[0].min(x0), hull[1].min(y0), hull[2].max(x1), hull[3].max(y1)];
        }
        let along = |axis: usize, place: u8, view: f32| {
            let (start, end) = match self.size[axis] {
                Some(size) => (0.0, size),
                None => (hull[axis], hull[axis + 2]),
            };
            let (size, offset) = (end - start, self.offset[axis]);
            let at = match place {
                0 => offset,
                1 => ((view - size) / 2.0).floor() + offset,
                _ => view - size - offset,
            };
            at - start
        };
        [along(0, self.anchor.across, view.0), along(1, self.anchor.down, view.1)]
    }

    fn weight(&self) -> Weight {
        let mut w = Weight { elements: self.elements.len(), ..Weight::default() };
        for e in &self.elements {
            match e {
                Element::Text(t) => w.chars += t.text.chars().count(),
                Element::Item(_) => w.items += 1,
                _ => {}
            }
        }
        w
    }
}

/// The lists `name`'s view shows, lowest first.
pub fn shown_to<'a>(lists: &'a [Arc<List>], name: &'a str) -> impl Iterator<Item = &'a Arc<List>> {
    lists.iter().filter(move |l| match &l.seat {
        Some(seat) => seat == name,
        None => !lists.iter().any(|o| o.id == l.id && o.seat.as_deref() == Some(name)),
    })
}

/// What lists hold, for the limits.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Weight {
    pub elements: usize,
    pub items: usize,
    pub chars: usize,
}

impl Weight {
    const OF_A_MOD: Weight =
        Weight { elements: limits::HUD_ELEMENTS, items: limits::HUD_ITEMS, chars: limits::HUD_CHARS };
    const OF_ALL: Weight =
        Weight { elements: limits::HUD_ELEMENTS_ALL, items: limits::HUD_ITEMS_ALL, chars: limits::HUD_CHARS_ALL };

    fn plus(self, o: Weight) -> Weight {
        Weight { elements: self.elements + o.elements, items: self.items + o.items, chars: self.chars + o.chars }
    }

    fn less(self, o: Weight) -> Weight {
        Weight {
            elements: self.elements.saturating_sub(o.elements),
            items: self.items.saturating_sub(o.items),
            chars: self.chars.saturating_sub(o.chars),
        }
    }

    /// What of this is over `most`.
    fn over(self, most: Weight) -> Option<String> {
        let each = [
            (self.elements, most.elements, "elements"),
            (self.items, most.items, "items"),
            (self.chars, most.chars, "characters of text"),
        ];
        each.iter().find(|(n, most, _)| n > most).map(|(_, most, what)| format!("{most} {what}"))
    }
}

/// What the HUDs of all mods in a world hold together.
#[derive(Debug, Default)]
pub struct Totals(Mutex<Weight>);

impl Totals {
    fn change(&self, f: impl FnOnce(Weight) -> Weight) {
        let mut w = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        *w = f(*w);
    }

    pub fn weight(&self) -> Weight {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The HUD of one mod. It goes when the mod stops.
#[derive(Debug, Default)]
pub struct Hud {
    /// In the order they are drawn: the one that was set first is lowest,
    /// and setting it again leaves it there.
    lists: Vec<Arc<List>>,
    /// Changes whenever the lists do.
    revision: u64,
    weight: Weight,
    totals: Option<Arc<Totals>>,
    /// The different components its items had, and their length.
    components: (HashSet<u64>, usize),
}

impl Drop for Hud {
    fn drop(&mut self) {
        if let Some(totals) = &self.totals {
            totals.change(|t| t.less(self.weight));
        }
    }
}

impl Hud {
    pub fn lists(&self) -> &[Arc<List>] {
        &self.lists
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn weight(&self) -> Weight {
        self.weight
    }

    fn weigh(&mut self, weight: Weight, totals: &Arc<Totals>) {
        totals.change(|t| t.less(self.weight).plus(weight));
        self.totals.get_or_insert_with(|| totals.clone());
        self.weight = weight;
    }

    fn set(&mut self, list: List, totals: &Arc<Totals>) -> Result<(), String> {
        // For every seat: in place of each seat's own, too.
        let goes = |l: &List| l.id == list.id && (list.seat.is_none() || l.seat == list.seat);
        let old: Vec<usize> = (0..self.lists.len()).filter(|i| goes(&self.lists[*i])).collect();
        if let [one] = old[..]
            && *self.lists[one] == list
        {
            return Ok(());
        }
        if self.lists.len() - old.len() >= limits::HUD_LISTS {
            return Err(format!("a mod's HUD can have {} lists at most", limits::HUD_LISTS));
        }
        let gone = old.iter().fold(Weight::default(), |w, i| w.plus(self.lists[*i].weight()));
        let weight = self.weight.less(gone).plus(list.weight());
        if let Some(over) = weight.over(Weight::OF_A_MOD) {
            return Err(format!("a mod's HUD can hold {over} at most"));
        }
        if let Some(over) = totals.weight().less(self.weight).plus(weight).over(Weight::OF_ALL) {
            return Err(format!("the HUDs of all mods together can hold {over} at most"));
        }
        self.weigh(weight, totals);
        // Beside the list of the same id, if another seat has one.
        let place = self.lists.iter().position(|l| l.id == list.id);
        self.lists.retain(|l| !goes(l));
        let place = place.unwrap_or(self.lists.len()).min(self.lists.len());
        self.lists.insert(place, Arc::new(list));
        self.revision += 1;
        Ok(())
    }

    /// Takes out the lists `goes` names; whether there were any.
    fn take(&mut self, goes: impl Fn(&List) -> bool) -> bool {
        let gone = self.lists.iter().filter(|l| goes(l)).fold(Weight::default(), |w, l| w.plus(l.weight()));
        let before = self.lists.len();
        self.lists.retain(|l| !goes(l));
        if self.lists.len() == before {
            return false;
        }
        let left = self.weight.less(gone);
        if let Some(totals) = self.totals.clone() {
            self.weigh(left, &totals);
        }
        self.revision += 1;
        true
    }

    /// Drops the lists of players who aren't at the window any more.
    pub fn keep_seats(&mut self, here: impl Fn(&str) -> bool) {
        self.take(|l| l.seat.as_deref().is_some_and(|name| !here(name)));
    }

    /// Whether the mod may show an item with these components: the game
    /// keeps every different one until it ends.
    fn meet(&mut self, components: &Value) -> Result<(), String> {
        let Some(components) = components.as_object() else { return Ok(()) };
        // Damage is a number of the stack's own.
        let kept = components.iter().filter(|(k, _)| k.strip_prefix("minecraft:").unwrap_or(k) != "damage");
        let kept: Vec<(&String, &Value)> = kept.collect();
        if kept.is_empty() {
            return Ok(());
        }
        let text = serde_json::to_string(&kept).unwrap_or_default();
        if text.len() > limits::HUD_ITEM_BYTES {
            return Err(format!("its components are longer than {} KiB", limits::HUD_ITEM_BYTES >> 10));
        }
        // What is in a box in a box takes more room at each step.
        if kept.iter().any(|(_, v)| deeper_than(v, limits::HUD_ITEM_DEPTH)) {
            return Err("its components are nested too deeply".into());
        }
        let mut hash = DefaultHasher::new();
        text.hash(&mut hash);
        let (seen, bytes) = &mut self.components;
        if !seen.contains(&hash.finish()) {
            if *bytes + text.len() > limits::HUD_ITEM_BYTES_ALL {
                return Err("the mod's HUD showed too many different items with components".into());
            }
            seen.insert(hash.finish());
            *bytes += text.len();
        }
        Ok(())
    }
}

fn deeper_than(v: &Value, depth: usize) -> bool {
    let Some(depth) = depth.checked_sub(1) else { return true };
    match v {
        Value::Array(list) => list.iter().any(|v| deeper_than(v, depth)),
        Value::Object(o) => o.values().any(|v| deeper_than(v, depth)),
        _ => false,
    }
}

fn wrong(name: &str, wanted: &str) -> OpError {
    Args::wrong(name, wanted)
}

/// A distance in GUI pixels, 0 when it is left out.
fn coordinate(args: &Args, name: &str) -> Result<f32, OpError> {
    let n = args.num_or(name, 0.0)?;
    if n.abs() > limits::HUD_FAR {
        return Err(wrong(name, &format!("a number from -{0} to {0}", limits::HUD_FAR)));
    }
    Ok(n as f32)
}

fn length(args: &Args, name: &str, default: Option<f64>) -> Result<f32, OpError> {
    let n = match default {
        Some(default) => args.num_or(name, default)?,
        None => args.num(name)?,
    };
    if !(0.0..=limits::HUD_LONG).contains(&n) {
        return Err(wrong(name, &format!("a number from 0 to {}", limits::HUD_LONG)));
    }
    Ok(n as f32)
}

fn scale(args: &Args) -> Result<f32, OpError> {
    let n = args.num_or("scale", 1.0)?;
    let (least, most) = (limits::HUD_SCALE.start(), limits::HUD_SCALE.end());
    if !limits::HUD_SCALE.contains(&n) {
        return Err(wrong("scale", &format!("a number from {least} to {most}")));
    }
    Ok(n as f32)
}

/// `#RRGGBB`, `#AARRGGBB` or one of Java's sixteen colour names.
pub fn read_color(text: &str) -> Option<Argb> {
    if let Some(hex) = text.strip_prefix('#') {
        let digits = hex.bytes().all(|b| b.is_ascii_hexdigit());
        let value = u32::from_str_radix(hex, 16).ok().filter(|_| digits)?;
        return match hex.len() {
            6 => Some(0xFF00_0000 | value),
            8 => Some(value),
            _ => None,
        };
    }
    text::NAMED_COLORS.iter().find(|(name, _)| *name == text).map(|(_, rgb)| 0xFF00_0000 | rgb)
}

fn color(args: &Args, name: &str) -> Result<Option<Argb>, OpError> {
    let Some(v) = args.get(name) else { return Ok(None) };
    let read = v.as_str().and_then(read_color);
    read.map(Some).ok_or_else(|| wrong(name, "a colour such as \"#FF8800\", \"#80000000\" or \"gold\""))
}

/// The most bytes of text a component can turn into, and so about the work
/// of reading it: a translation may repeat what is filled in, and nest.
fn grows_to(v: &Value) -> usize {
    let all = |list: &[Value]| list.iter().fold(0usize, |n, v| n.saturating_add(grows_to(v)));
    match v {
        Value::String(s) => s.len(),
        Value::Array(list) => all(list),
        Value::Object(o) => {
            // Its own, however little it says.
            let mut size = 16usize;
            for (key, v) in o {
                size = size.saturating_add(match (key.as_str(), v) {
                    ("with", _) => 0,
                    // An event's own fields.
                    ("hover_event" | "click_event", Value::Object(e)) => {
                        e.values().fold(0, |n, v| usize::saturating_add(n, grows_to(v)))
                    }
                    (_, v) => grows_to(v),
                });
            }
            if let Some(key) = o.get("translate").and_then(Value::as_str) {
                let template = crate::dialog::text::translation(key);
                let fallback = o.get("fallback").and_then(Value::as_str);
                let holes = |t: &str| t.bytes().filter(|b| *b == b'%').count();
                let holes = holes(key).max(template.as_deref().map_or(0, holes)).max(fallback.map_or(0, holes));
                let with = o.get("with").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
                // Each is looked at once: they nest.
                let (mut together, mut longest) = (0usize, 0);
                for grown in with.iter().map(grows_to) {
                    (together, longest) = (together.saturating_add(grown), longest.max(grown));
                }
                size = size
                    .saturating_add(template.map_or(0, |t| t.len()))
                    .saturating_add(together)
                    .saturating_add(holes.saturating_mul(longest));
            }
            size
        }
        // As text.
        _ => 32,
    }
}

/// A text: plain or a component, with `wrap` and `scale` beside it, as
/// `hud.set` and `screen.text_size` take them.
pub(super) fn read_text(ctx: &mut Ctx, args: &Args, name: &str) -> Result<TextBox, OpError> {
    let v = args.get(name).ok_or_else(|| wrong(name, "text"))?;
    let bytes = grows_to(v);
    if bytes > limits::HUD_TEXT_BYTES {
        return Err(format!("\"{name}\" is too long").into());
    }
    ctx.charge(bytes as u64)?;
    let read = match v {
        Value::String(_) | Value::Object(_) | Value::Array(_) => text::from_json(v),
        _ => None,
    };
    let read = read.ok_or_else(|| wrong(name, "text or a text component"))?;
    let chars = read.chars().count();
    if chars > limits::HUD_TEXT_CHARS {
        return Err(format!("\"{name}\" is longer than {} characters", limits::HUD_TEXT_CHARS).into());
    }
    let wrap = args.get("wrap").map(|_| args.int_in("wrap", 1, limits::HUD_LONG as i32)).transpose()?;
    // Breaking it looks at its runs again for every line.
    let lines = if wrap.is_some() { chars } else { read.bytes().filter(|b| *b == b'\n').count() + 1 };
    ctx.charge(limits::HUD_CHAR_FUEL * chars as u64 + 4 * lines as u64 * (read.runs().len() as u64 + 1))?;
    Ok(TextBox {
        at: [0.0; 2],
        text: read,
        color: 0xFFFF_FFFF,
        shadow: true,
        align: Align::Left,
        scale: scale(args)?,
        wrap,
    })
}

fn read_frame(args: &Args, high: Option<f64>, color: Argb, border: Option<Argb>) -> Result<Frame, OpError> {
    let border_width = length(args, "border_width", Some(1.0))?;
    Ok(Frame {
        at: [coordinate(args, "x")?, coordinate(args, "y")?],
        size: [length(args, "width", None)?, length(args, "height", high)?],
        color,
        border: border.unwrap_or(0),
        border_width,
    })
}

/// A texture's id with its namespace, `minecraft` where none is given.
fn read_texture(id: &str) -> Option<Arc<str>> {
    let (namespace, path) = id.split_once(':').unwrap_or(("minecraft", id));
    let fine = id.len() <= limits::TEXTURE_BYTES && crate::resource_pack::stack::valid_location(namespace, path);
    fine.then(|| format!("{namespace}:{path}").into())
}

fn read_element(ctx: &mut Ctx, v: &Value) -> Result<Element, OpError> {
    let args = Args(v.as_object().cloned().ok_or("must be an object")?);
    let at = [coordinate(&args, "x")?, coordinate(&args, "y")?];
    Ok(match args.str("type")? {
        "rect" => {
            let (fill, border) = (color(&args, "color")?, color(&args, "border")?);
            if fill.is_none() && border.is_none() {
                return Err("a rect needs a \"color\" or a \"border\"".into());
            }
            Element::Rect(read_frame(&args, None, fill.unwrap_or(0), border)?)
        }
        "text" => {
            let text = read_text(ctx, &args, "text")?;
            let align = match args.opt_str("align")? {
                None | Some("left") => Align::Left,
                Some("center") => Align::Center,
                Some("right") => Align::Right,
                Some(_) => return Err(wrong("align", "\"left\", \"center\" or \"right\"")),
            };
            Element::Text(TextBox {
                at,
                color: color(&args, "color")?.unwrap_or(text.color),
                shadow: args.bool_or("shadow", true)?,
                align,
                ..text
            })
        }
        "item" => {
            ctx.charge(limits::HUD_ITEM_FUEL)?;
            let item = args.get("item").ok_or_else(|| wrong("item", "an item"))?;
            ctx.charge(limits::BYTE_FUEL * json_len(item) as u64)?;
            ctx.me.ext.get::<Hud>().meet(&item["components"])?;
            let stack = values::read_item(item)?.ok_or_else(|| wrong("item", "an item that isn't empty"))?;
            Element::Item(Item { at, stack, scale: scale(&args)?, decorations: args.bool_or("decorations", true)? })
        }
        "image" => {
            let texture = read_texture(args.str("texture")?)
                .ok_or_else(|| wrong("texture", "a texture's id such as \"minecraft:item/apple\""))?;
            let part = match args.get("part") {
                None => None,
                Some(_) => {
                    let part = args.list("part")?.iter().map(super::number).collect::<Option<Vec<f64>>>();
                    let part = part.filter(|p| {
                        let side = 0.0..=f64::from(limits::HUD_IMAGE_SIDE);
                        p.len() == 4 && p.iter().all(|n| side.contains(n)) && p[2] > 0.0 && p[3] > 0.0
                    });
                    let part = part.ok_or_else(|| wrong("part", "[x, y, width, height] in the picture"))?;
                    Some([part[0] as f32, part[1] as f32, part[2] as f32, part[3] as f32])
                }
            };
            Element::Image(Image {
                at,
                size: [length(&args, "width", Some(16.0))?, length(&args, "height", Some(16.0))?],
                texture,
                part,
                color: color(&args, "color")?.unwrap_or(0xFFFF_FFFF),
            })
        }
        "bar" => {
            let toward = match args.opt_str("toward")? {
                None | Some("right") => Toward::Right,
                Some("left") => Toward::Left,
                Some("up") => Toward::Up,
                Some("down") => Toward::Down,
                Some(_) => return Err(wrong("toward", "\"right\", \"left\", \"up\" or \"down\"")),
            };
            let background = color(&args, "background")?.unwrap_or(0xFF00_0000);
            Element::Bar(Bar {
                back: read_frame(&args, Some(5.0), background, color(&args, "border")?)?,
                color: color(&args, "color")?.unwrap_or(0xFFFF_FFFF),
                value: args.num("value")?.clamp(0.0, 1.0) as f32,
                toward,
            })
        }
        _ => return Err(wrong("type", "\"rect\", \"text\", \"item\", \"image\" or \"bar\"")),
    })
}

fn read_id(args: &Args) -> Result<&str, OpError> {
    let id = args.str("id")?;
    if id.is_empty() || id.chars().count() > limits::HUD_ID_CHARS {
        return Err(wrong("id", &format!("1 to {} characters", limits::HUD_ID_CHARS)));
    }
    Ok(id)
}

/// The player whose seat a request names.
fn seat_name(ctx: &Ctx, args: &Args) -> Result<Option<String>, OpError> {
    let named = named_seat(ctx, args)?;
    Ok(named.and_then(|(scene, at)| scene.seats.get(at).map(|s| s.name.clone())))
}

/// `hud.set {id, anchor?, x?, y?, width?, height?, elements, seat? | player?}`.
fn set(ctx: &mut Ctx, args: &Args) -> OpResult {
    let id = read_id(args)?.to_owned();
    let seat = seat_name(ctx, args)?;
    let anchor = match args.opt_str("anchor")? {
        None => Anchor { across: 0, down: 0 },
        Some(name) => Anchor::parse(name).ok_or_else(|| wrong("anchor", &Anchor::NAMES.join(", ")))?,
    };
    let offset = [coordinate(args, "x")?, coordinate(args, "y")?];
    let mut size = [None; 2];
    for (size, name) in size.iter_mut().zip(["width", "height"]) {
        if args.get(name).is_some() {
            *size = Some(length(args, name, None)?);
        }
    }
    let given = args.list("elements")?;
    if given.len() > limits::HUD_ELEMENTS {
        return Err(format!("a mod's HUD can hold {} elements at most", limits::HUD_ELEMENTS).into());
    }
    ctx.charge(limits::HUD_ELEMENT_FUEL * (1 + given.len() as u64))?;
    let mut elements = Vec::with_capacity(given.len());
    for (i, v) in given.iter().enumerate() {
        elements.push(read_element(ctx, v).map_err(|e| match e {
            OpError::Message(why) => OpError::Message(format!("elements[{i}]: {why}")),
            stopped => stopped,
        })?);
    }
    let totals = ctx.local().hud.clone();
    let list = List { id, seat, anchor, offset, size, elements };
    ctx.me.ext.get::<Hud>().set(list, &totals)?;
    Ok(Value::Null)
}

/// `hud.remove {id, seat? | player?}`: whether it was there.
fn remove(ctx: &mut Ctx, args: &Args) -> OpResult {
    let (id, seat) = (read_id(args)?, seat_name(ctx, args)?);
    Ok(ctx.me.ext.get::<Hud>().take(|l| l.id == id && (seat.is_none() || l.seat == seat)).into())
}

/// `hud.clear {seat? | player?}`: whether anything was there.
fn clear(ctx: &mut Ctx, args: &Args) -> OpResult {
    let seat = seat_name(ctx, args)?;
    Ok(ctx.me.ext.get::<Hud>().take(|l| seat.is_none() || l.seat == seat).into())
}
