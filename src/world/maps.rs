//! Java 26.3 map components and saved map images. No map artwork is imported.
use super::{
    World,
    block::Block,
    temples::Kind,
    terrain::{Dimension, Generator},
    village::Style,
};
use crate::{
    inventory::{Stack, StackName},
    item::Item,
};
use glam::{DVec3, IVec2, IVec3};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq)]
pub struct Decoration {
    pub kind: String,
    pub x: f64,
    pub z: f64,
    /// Java Y rotation in degrees, before sixteenth-turn quantization.
    pub rotation: f32,
    /// v1.1 Track 1 (AUT-04c): `MapDecoration.name`, drawn under the
    /// marker: a banner marker's custom name (none for other markers).
    pub name: StackName,
}
/// R15c (AUT-04c): `MapBanner`: a banner a map marks (`toggleBanner`),
/// with its dye colour and (v1.1 Track 1) its custom name, the
/// `BannerBlockEntity`'s, none if it has none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapBanner {
    pub pos: IVec3,
    pub colour: u8,
    pub name: StackName,
}

/// Java's dye colour ids, for the `banner_<colour>` decoration types.
const DYE_IDS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// The `MapDecorationTypes` id of a banner marker of dye colour `colour`.
pub fn banner_decoration(colour: u8) -> String {
    format!("banner_{}", DYE_IDS[colour as usize % 16])
}

/// `DyeColor.getMapColor`: the map palette colour (`MapColor` id) of each
/// dye, which banner markers are drawn in.
pub const fn dye_map_color(colour: u8) -> u8 {
    const IDS: [u8; 16] = [8, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29];
    IDS[colour as usize % 16]
}

/// v1.1 Track 1 (AUT-04c): where `MapRenderer.render` draws a marker's
/// name, in map pixels, for a marker at `(x, y)` ([`MapData::decoration_view`]):
/// the text, `Font.width` wide, scaled by `clamp(25 / width, 0, 6 / 9)`,
/// centred on the marker with its top 4 pixels below the marker's centre,
/// white without a shadow over Java's text background (`Integer.MIN_VALUE`,
/// black at half opacity: [`NAME_BACKGROUND_ALPHA`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NameLayout {
    /// The text's top left.
    pub x: f32,
    pub y: f32,
    /// Map pixels per font pixel.
    pub scale: f32,
    /// `Font.width`, in font pixels.
    pub width: f32,
}

/// The alpha of Java's map name background, `0x80000000`.
pub const NAME_BACKGROUND_ALPHA: f32 = 128.0 / 255.0;

impl NameLayout {
    pub fn new(text: &str, x: f32, y: f32) -> Option<Self> {
        let width = crate::font::width(text) as f32;
        if width <= 0.0 {
            return None;
        }
        let scale = (25.0 / width).clamp(0.0, 6.0 / 9.0);
        Some(Self { x: x - width * scale / 2.0, y: y + 4.0, scale, width })
    }

    /// `Font.PreparedTextBuilder.markBackground`'s box: from a font pixel
    /// left of and above the text to its full advance and 9 rows below its
    /// top, as `[x0, y0, x1, y1]` in map pixels.
    pub fn background(&self) -> [f32; 4] {
        let s = self.scale;
        [self.x - s, self.y - s, self.x + self.width * s, self.y + 9.0 * s]
    }

    /// The text's ink as rectangles `[x, y, w, h]` in map pixels, one per
    /// run of a glyph row.
    pub fn glyphs<'a>(&self, text: &'a str) -> impl Iterator<Item = [f32; 4]> + 'a {
        let Self { x, y, scale, .. } = *self;
        let mut pen = 0;
        text.chars().flat_map(move |c| {
            let glyph = crate::font::glyph(c);
            let at = pen;
            pen += glyph.advance();
            glyph
                .runs()
                .map(move |(gx, gy, n)| [x + (at + gx) as f32 * scale, y + gy as f32 * scale, n as f32 * scale, scale])
        })
    }
}

/// v1.1 Track 1: a saved marker or banner entry with its custom name, if
/// it has one, as a fifth element (older saves have four, and read none).
fn named(mut entry: Value, name: StackName) -> Value {
    if let (Some(text), Some(list)) = (name.as_str(), entry.as_array_mut()) {
        list.push(json!(text));
    }
    entry
}

/// [`named`]'s fifth element: none when it's missing or not a valid name.
fn saved_name(v: &Value) -> StackName {
    v.as_str().and_then(StackName::new).unwrap_or_default()
}

/// The dye colour of a banner marker's decoration type.
pub fn banner_decoration_colour(kind: &str) -> Option<u8> {
    let id = kind.strip_prefix("banner_")?;
    DYE_IDS.iter().position(|&d| d == id).map(|i| i as u8)
}

#[derive(Clone, Debug, PartialEq)]
pub struct MapData {
    pub center: IVec2,
    pub scale: u8,
    pub dimension: Dimension,
    pub colors: Vec<u8>,
    pub decorations: Vec<Decoration>,
    pub tracking: bool,
    pub unlimited: bool,
    pub locked: bool,
    /// R15c (AUT-04c): `bannerMarkers`, saved with the map.
    pub banners: Vec<MapBanner>,
}
impl MapData {
    /// R15c (AUT-04c): `MapItemSavedData.toggleBanner`: a banner within the
    /// map's area gains a marker (`banner_<colour>`, turned 180°, named with
    /// the banner's custom name), or loses the one it has; a marker of
    /// another colour or name at the same block is replaced (Java's
    /// `MapBanner` record compares all three). Refused outside the area and
    /// once more than 256 markers are tracked. Returns whether anything
    /// changed.
    pub fn toggle_banner(&mut self, pos: IVec3, colour: u8, name: StackName) -> bool {
        let (x, z) = (f64::from(pos.x) + 0.5, f64::from(pos.z) + 0.5);
        let scale = f64::from(1u32 << self.scale);
        let (xd, zd) = ((x - f64::from(self.center.x)) / scale, (z - f64::from(self.center.y)) / scale);
        if !(-63.0..=63.0).contains(&xd) || !(-63.0..=63.0).contains(&zd) {
            return false;
        }
        let banner = MapBanner { pos, colour, name };
        if let Some(i) = self.banners.iter().position(|&b| b == banner) {
            self.banners.remove(i);
            self.remove_banner_decoration(pos);
            return true;
        }
        if self.decorations.len() > 256 {
            return false;
        }
        self.banners.retain(|b| b.pos != pos);
        self.remove_banner_decoration(pos);
        self.banners.push(banner);
        self.decorations.push(Decoration { kind: banner_decoration(colour), x, z, rotation: 180.0, name });
        true
    }

    fn remove_banner_decoration(&mut self, pos: IVec3) {
        let (x, z) = (f64::from(pos.x) + 0.5, f64::from(pos.z) + 0.5);
        self.decorations.retain(|d| !(banner_decoration_colour(&d.kind).is_some() && d.x == x && d.z == z));
    }

    /// R15c (AUT-04c): `MapItemSavedData.checkBanners` for the columns an
    /// update sampled: a marked banner whose block no longer holds a banner
    /// of its colour and name (v1.1 Track 1: Java compares the whole
    /// `MapBanner`, so renaming it drops the marker) loses its marker.
    /// `banner_at` is the colour and custom name of the banner at a block,
    /// if any.
    pub fn check_banners(&mut self, columns: &[(i32, i32)], banner_at: impl Fn(IVec3) -> Option<(u8, StackName)>) {
        if self.banners.is_empty() {
            return;
        }
        let gone: Vec<IVec3> = self
            .banners
            .iter()
            .filter(|b| columns.contains(&(b.pos.x, b.pos.z)) && banner_at(b.pos) != Some((b.colour, b.name)))
            .map(|b| b.pos)
            .collect();
        for pos in gone {
            self.banners.retain(|b| b.pos != pos);
            self.remove_banner_decoration(pos);
        }
    }
    pub fn fresh(x: i32, z: i32, scale: u8, dimension: Dimension, tracking: bool, unlimited: bool) -> Self {
        let scale = scale.min(4);
        let size = 128 << scale;
        let snap = |v: i32| ((i64::from(v) + 64).div_euclid(size as i64) * size as i64 + size as i64 / 2 - 64) as i32;
        Self {
            center: IVec2::new(snap(x), snap(z)),
            scale,
            dimension,
            colors: vec![0; 16384],
            decorations: Vec::new(),
            tracking,
            unlimited,
            locked: false,
            banners: Vec::new(),
        }
    }
    /// MapItemSavedData.calculateDecorationLocationAndType. Coordinates are
    /// quantized to half-pixels and rotations to sixteenths of a turn.
    pub fn decoration_view(&self, d: &Decoration) -> Option<(f32, f32, u8, bool)> {
        let scale = (1 << self.scale) as f32;
        let x = (d.x - self.center.x as f64) as f32 / scale;
        let z = (d.z - self.center.y as f64) as f32 / scale;
        let inside = (-63.0..=63.0).contains(&x) && (-63.0..=63.0).contains(&z);
        let player = d.kind == "player";
        if !inside && !self.unlimited && (!player || x.abs() >= 320.0 || z.abs() >= 320.0) {
            return None;
        }
        let clamp = |v: f32| {
            if v <= -63.0 {
                -128i8
            } else if v >= 63.0 {
                127i8
            } else {
                (v * 2.0 + 0.5) as i8
            }
        };
        let rotation = (((d.rotation + if d.rotation < 0.0 { -8.0 } else { 8.0 }) * 16.0 / 360.0) as i32 & 15) as u8;
        Some((clamp(x) as f32 / 2.0 + 64.0, clamp(z) as f32 / 2.0 + 64.0, rotation, player && !inside))
    }
    /// `MapItemSavedData.locked`: the same image and markers, frozen.
    pub fn locked_copy(&self) -> Self {
        Self { locked: true, ..self.clone() }
    }
    /// `MapItemSavedData.scaled`: a blank map one scale out (at most 4),
    /// centred on the grid square of the new scale that holds this centre.
    pub fn scaled(&self) -> Self {
        Self::fresh(
            self.center.x,
            self.center.y,
            self.scale.saturating_add(1).min(4),
            self.dimension,
            self.tracking,
            self.unlimited,
        )
    }
    /// MapItem.update. Samples return (map colour, surface height, fluid depth).
    /// Missing columns are skipped, so inspecting a map never loads terrain.
    pub fn update(&mut self, pos: DVec3, step: u32, mut sample: impl FnMut(i32, i32) -> Option<(u8, i32, i32)>) {
        if self.locked {
            return;
        }
        let scale = 1 << self.scale;
        let px = (pos.x - self.center.x as f64).floor() as i32 / scale + 64;
        let pz = (pos.z - self.center.y as f64).floor() as i32 / scale + 64;
        let ceiling = self.dimension == Dimension::Nether;
        let radius = 128 / scale / if ceiling { 2 } else { 1 };
        let mut consecutive = false;
        for x in px - radius + 1..px + radius {
            if x & 15 != (step as i32 & 15) && !consecutive {
                continue;
            }
            consecutive = false;
            let mut previous = 0.0;
            for z in pz - radius - 1..pz + radius {
                if !(0..128).contains(&x) || !(-1..128).contains(&z) {
                    continue;
                }
                let wx = (self.center.x / scale + x - 64) * scale;
                let wz = (self.center.y / scale + z - 64) * scale;
                let mut colors = [0u16; 64];
                let mut order = [0usize; 64];
                let mut order_len = 0;
                let mut height = 0.0;
                let mut depth = 0;
                let mut available = true;
                if ceiling {
                    if sample(wx, wz).is_none() {
                        continue;
                    }
                    let mut noise = wx.wrapping_add(wz.wrapping_mul(231871));
                    noise = noise.wrapping_mul(noise).wrapping_mul(31287121).wrapping_add(noise.wrapping_mul(11));
                    order[0] = if noise >> 20 & 1 == 0 { 10 } else { 11 };
                    order_len = 1;
                    height = 100.0;
                } else {
                    for dx in 0..scale {
                        for dz in 0..scale {
                            if let Some((color, h, d)) = sample(wx + dx, wz + dz) {
                                let color = color.min(63) as usize;
                                if colors[color] == 0 {
                                    order[order_len] = color;
                                    order_len += 1;
                                }
                                colors[color] += 1;
                                height += h as f64 / (scale * scale) as f64;
                                depth += d;
                            } else {
                                available = false;
                            }
                        }
                    }
                }
                if !available {
                    continue;
                }
                let order = &order[..order_len];
                let color = order.first().copied().map_or(0, |first| {
                    order.iter().copied().fold(first, |best, c| if colors[c] > colors[best] { c } else { best })
                });
                // Ties retain LinkedHashMultiset encounter order.
                let parity = ((x + z) & 1) as f64;
                let diff = if color == 12 {
                    (depth / (scale * scale)) as f64 * 0.1 + parity * 0.2
                } else {
                    (height - previous) * 4.0 / (scale + 4) as f64 + (parity - 0.5) * 0.4
                };
                let brightness = if color == 12 {
                    if diff < 0.5 {
                        2
                    } else if diff > 0.9 {
                        0
                    } else {
                        1
                    }
                } else if diff > 0.6 {
                    2
                } else if diff < -0.6 {
                    0
                } else {
                    1
                };
                previous = height;
                let distance = (x - px).pow(2) + (z - pz).pow(2);
                if z >= 0 && distance < radius * radius && (distance <= (radius - 2).pow(2) || (x + z) & 1 != 0) {
                    let pixel = &mut self.colors[(z * 128 + x) as usize];
                    let packed = color as u8 * 4 + brightness;
                    consecutive |= *pixel != packed;
                    *pixel = packed;
                }
            }
        }
    }
    pub fn biome_preview(&mut self, mut watery: impl FnMut(i32, i32) -> bool) {
        let scale = 1 << self.scale;
        let mut water = [false; 16384];
        for z in 0..128 {
            for x in 0..128 {
                water[z * 128 + x] = watery(
                    (self.center.x / scale + x as i32 - 64) * scale,
                    (self.center.y / scale + z as i32 - 64) * scale,
                );
            }
        }
        for x in 1..127 {
            for z in 1..127 {
                let mut n = 0;
                for dx in -1..=1 {
                    for dz in -1..=1 {
                        if (dx != 0 || dz != 0) && water[((z as i32 + dz) * 128 + x as i32 + dx) as usize] {
                            n += 1;
                        }
                    }
                }
                let (color, brightness) = if water[z * 128 + x] {
                    if n > 7 {
                        if z % 2 != 0 {
                            continue;
                        }
                        let wave = ((x as i32 + (java_sin(z as f32) * 7.0) as i32) / 8) % 5;
                        (
                            15,
                            match wave {
                                0 | 4 => 0,
                                1 | 3 => 1,
                                2 => 2,
                                _ => 3,
                            },
                        )
                    } else {
                        (
                            15,
                            if n > 5 {
                                1
                            } else if n > 1 {
                                0
                            } else {
                                3
                            },
                        )
                    }
                } else if n > 0 {
                    (26, if n > 3 { 1 } else { 3 })
                } else {
                    continue;
                };
                self.colors[z * 128 + x] = color * 4 + brightness;
            }
        }
    }
}
/// `MapPostProcessing` (Java's `map_post_processing` component), carried in
/// a map stack's [`Stack::entity_data`] between the crafting or cartography
/// result and the take that applies it (`MapItem.onCraftedBy`).
pub const POST_SCALE: u32 = 1;
pub const POST_LOCK: u32 = 2;
/// `MapItemSavedData`'s largest `scale`.
pub const MAX_SCALE: u8 = 4;

/// `#extendable_maps`: only the plain filled map zooms out.
pub fn extendable(item: Item) -> bool {
    if let Some(v) = crate::datapack::game_tags::item(crate::datapack::game_tags::ItemTag::ExtendableMaps, item) {
        return v;
    }
    item == Item::FILLED_MAP
}

/// `MapId.addToTooltip` (R7b, GEN-06): the grey lines under a filled
/// map's name. `data` is the map's saved data, if the client has it.
/// Unnamed maps that aren't waiting on a crafting result show their id;
/// locked maps say so; advanced tooltips (F3 + H) add the scale and level.
pub fn tooltip_lines(stack: &Stack, data: Option<&MapData>, advanced: bool) -> Vec<String> {
    let Some(id) = stack.map_id.filter(|_| has_map_id(stack)) else { return Vec::new() };
    let Some(data) = data else { return vec!["Unknown Map".to_owned()] };
    let post = stack.entity_data;
    let mut out = Vec::new();
    if stack.name.as_str().is_none() && post != POST_SCALE && post != POST_LOCK {
        out.push(format!("Id #{id}"));
    }
    if data.locked || post == POST_LOCK {
        out.push("Locked".to_owned());
    }
    if advanced {
        let scale = (data.scale + u8::from(post == POST_SCALE)).min(MAX_SCALE);
        out.push(format!("Scaling at 1:{}", 1u32 << scale));
        out.push(format!("(Level {scale}/{MAX_SCALE})"));
    }
    out
}

/// A stack with a `map_id` (`DataComponents.MAP_ID`).
pub fn has_map_id(stack: &Stack) -> bool {
    stack.map_id.is_some() && stack.item.is_map() && stack.item != Item::MAP
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct MapStorage {
    pub next_id: u32,
    /// Saved global simulation age for Nether decoration rotation and copper
    /// golem weathering; transferred with maps between dimensions.
    pub game_ticks: u64,
    pub maps: BTreeMap<u32, MapData>,
    steps: BTreeMap<(u32, u64), u32>,
    /// Structure starts explorer maps have referenced, as destination tag
    /// and start chunk (`StructureStart.references`, which
    /// `skip_existing_chunks` searches skip). v0.15 Track F's five maps
    /// record and honour them.
    pub references: BTreeSet<(String, i32, i32)>,
}
impl MapStorage {
    pub fn create(&mut self, map: MapData, item: Item) -> Stack {
        let id = self.next_id;
        self.next_id = id.checked_add(1).expect("map id exhausted");
        self.maps.insert(id, map);
        Stack { map_id: Some(id), ..Stack::new(item, 1) }
    }
    /// `CartographyTableMenu.setupResultSlot` for the map and additional
    /// slots: paper zooms an unlocked filled map out (below scale 4), a
    /// glass pane locks an unlocked map, an empty map makes two copies.
    pub fn cartography_result(&self, map: Option<Stack>, extra: Option<Stack>) -> Option<Stack> {
        let (map, extra) = (map?, extra?);
        if !has_map_id(&map) {
            return None;
        }
        let data = self.maps.get(&map.map_id?)?;
        if extra.item == Item::PAPER && extendable(map.item) && !data.locked && data.scale < MAX_SCALE {
            Some(Stack { count: 1, entity_data: POST_SCALE, ..map })
        } else if extra.item == Item::from_block(Block::GLASS_PANE) && !data.locked {
            Some(Stack { count: 1, entity_data: POST_LOCK, ..map })
        } else if extra.item == Item::MAP {
            Some(Stack { count: 2, ..map })
        } else {
            None
        }
    }

    /// `MapExtendingRecipe`: a filled map ringed by eight paper. Java only
    /// checks the scale here, so a locked map zooms out to an unlocked one.
    pub fn extending_result(&self, cells: &[Option<Stack>]) -> Option<Stack> {
        if cells.len() != 9 {
            return None;
        }
        let map = cells[4]?;
        let ring = cells.iter().enumerate().all(|(i, c)| i == 4 || c.is_some_and(|s| s.item == Item::PAPER));
        if !ring || !extendable(map.item) || !has_map_id(&map) {
            return None;
        }
        (self.maps.get(&map.map_id?)?.scale < MAX_SCALE).then_some(Stack { count: 1, entity_data: POST_SCALE, ..map })
    }

    /// `MapItem.onCraftedBy`: applies a result's post-processing, giving it
    /// a new map id holding the zoomed-out or locked map.
    pub fn post_process(&mut self, stack: &mut Stack) {
        if !stack.item.is_map() || stack.entity_data == 0 {
            return;
        }
        let post = std::mem::take(&mut stack.entity_data);
        let Some(data) = stack.map_id.and_then(|id| self.maps.get(&id)) else { return };
        let data = match post {
            POST_SCALE => data.scaled(),
            POST_LOCK => data.locked_copy(),
            _ => return,
        };
        let id = self.next_id;
        self.next_id = id.checked_add(1).expect("map id exhausted");
        self.maps.insert(id, data);
        stack.map_id = Some(id);
    }

    /// A map stack's scale and lock, for its tooltip (`MapItem.appendHoverText`).
    pub fn describe(&self, stack: &Stack) -> Option<(u8, bool)> {
        let data = self.maps.get(&stack.map_id?)?;
        Some((data.scale, data.locked))
    }

    /// [`MapStorage::explorer`] for a rolled stack; an abandoned camp map
    /// skips camps an earlier map referenced (`skip_existing_chunks`).
    pub fn explorer_stack(&mut self, g: &Generator, from: IVec3, stack: Stack, radius: i32) -> Option<Stack> {
        if stack.item == super::camp_maps::CAMP_MAP {
            let i =
                (stack.entity_data as usize).checked_sub(1).filter(|&i| i < super::camp_maps::DESTINATIONS.len())?;
            let tag = super::camp_maps::tag(i);
            let known = |s: IVec2| self.references.contains(&(tag.clone(), s.x, s.y));
            let start = super::camp_maps::locate(g, from, super::camp_maps::DESTINATIONS[i].0, radius, &known)?;
            self.references.insert((tag, start.x, start.y));
            let data = explorer_data(g, IVec3::new(start.x * 16, 0, start.y * 16), stack.item);
            return Some(self.create(data, stack.item));
        }
        self.explorer(g, from, stack.item, radius)
    }

    pub fn explorer(&mut self, g: &Generator, from: IVec3, item: Item, radius: i32) -> Option<Stack> {
        if let Some(m) = super::explorer_maps::get(item) {
            let known = |tag: &str, s: IVec2| self.references.contains(&(tag.to_owned(), s.x, s.y));
            let start = super::explorer_maps::locate(g, from, item, radius, &known)?;
            self.references.insert((m.destination.to_owned(), start.x, start.y));
            let data = explorer_data(g, IVec3::new(start.x * 16, 0, start.y * 16), item);
            return Some(self.create(data, item));
        }
        let data = explorer_map(g, from, item, radius)?;
        Some(self.create(data, item))
    }

    /// R7c: [`MapStorage::claim_target`] for an abandoned camp map to
    /// destination `i` (its tag, `on_abandoned_camp_<biome>`, names the
    /// references, as `skip_existing_chunks` keys them).
    pub fn claim_camp_target(&mut self, i: usize, data: &MapData) -> bool {
        let Some(d) = data.decorations.iter().find(|d| d.kind == super::camp_maps::DECORATION) else { return true };
        let key = (super::camp_maps::tag(i), (d.x as i32).div_euclid(16), (d.z as i32).div_euclid(16));
        self.references.insert(key)
    }

    /// Whether an explorer map drawn away from the world (a worker's chest)
    /// points at a start an earlier map already referenced; otherwise the
    /// start gains its reference. Maps without `skip_existing_chunks`
    /// handling always pass.
    pub fn claim_target(&mut self, item: Item, data: &MapData) -> bool {
        let Some(m) = super::explorer_maps::get(item) else { return true };
        let Some(d) = data.decorations.iter().find(|d| d.kind == m.decoration) else { return true };
        let key = (m.destination.to_owned(), (d.x as i32).div_euclid(16), (d.z as i32).div_euclid(16));
        self.references.insert(key)
    }
    pub fn serialize(&self) -> String {
        let maps: Vec<_> = self.maps.iter().map(|(id,m)| json!({"id":id,"x":m.center.x,"z":m.center.y,"scale":m.scale,"dimension":m.dimension.name(),"tracking":m.tracking,"unlimited":m.unlimited,"locked":m.locked,"colors":m.colors.iter().map(|b|format!("{b:02x}")).collect::<String>(),"decorations":m.decorations.iter().map(|d|named(json!([d.kind,d.x,d.z,d.rotation]),d.name)).collect::<Vec<_>>(),"banners":m.banners.iter().map(|b|named(json!([b.pos.x,b.pos.y,b.pos.z,b.colour]),b.name)).collect::<Vec<_>>()})).collect();
        let references: Vec<_> = self.references.iter().map(|(tag, x, z)| json!([tag, x, z])).collect();
        json!({"version":1,"next":self.next_id,"time":self.game_ticks,"maps":maps,"references":references}).to_string()
    }
    pub fn load(text: &str) -> Option<Self> {
        let v: Value = serde_json::from_str(text).ok()?;
        let mut out = Self {
            next_id: u32::try_from(v["next"].as_u64()?).ok()?,
            game_ticks: v["time"].as_u64().unwrap_or(0),
            ..Self::default()
        };
        for m in v["maps"].as_array()? {
            let id = u32::try_from(m["id"].as_u64()?).ok()?;
            let mut data = MapData::fresh(
                0,
                0,
                m["scale"].as_u64()?.try_into().ok()?,
                Dimension::from_name(m["dimension"].as_str()?)?,
                m["tracking"].as_bool()?,
                m["unlimited"].as_bool()?,
            );
            data.center = IVec2::new(m["x"].as_i64()?.try_into().ok()?, m["z"].as_i64()?.try_into().ok()?);
            data.locked = m["locked"].as_bool().unwrap_or(false);
            let hex = m["colors"].as_str()?;
            if hex.len() != 32768 || !hex.is_ascii() {
                return None;
            }
            data.colors =
                (0..16384).map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()).collect::<Option<Vec<_>>>()?;
            for d in m["decorations"].as_array()? {
                data.decorations.push(Decoration {
                    kind: d[0].as_str()?.into(),
                    x: d[1].as_f64()?,
                    z: d[2].as_f64()?,
                    rotation: d[3].as_f64()? as f32,
                    name: saved_name(&d[4]),
                });
            }
            // R15c: saves before banner markers have none.
            for b in m["banners"].as_array().into_iter().flatten() {
                let int = |i: usize| b[i].as_i64().and_then(|v| i32::try_from(v).ok());
                let (Some(x), Some(y), Some(z), Some(colour)) = (int(0), int(1), int(2), int(3)) else { continue };
                if (0..16).contains(&colour) {
                    let name = saved_name(&b[4]);
                    data.banners.push(MapBanner { pos: IVec3::new(x, y, z), colour: colour as u8, name });
                }
            }
            out.next_id = out.next_id.max(id.checked_add(1)?);
            out.maps.insert(id, data);
        }
        // Saves before v0.15 Track F have no references.
        for r in v["references"].as_array().into_iter().flatten() {
            let (tag, x, z) = (r[0].as_str()?, r[1].as_i64()?, r[2].as_i64()?);
            out.references.insert((tag.to_owned(), i32::try_from(x).ok()?, i32::try_from(z).ok()?));
        }
        Some(out)
    }
}
/// Buried treasure is a spacing-1 random spread, so Java's ring search counts
/// 16-block chunks: `radius` rings is `radius` chunks.
fn buried_treasure(g: &Generator, from: IVec3, radius: i32) -> Option<IVec3> {
    g.buried_treasure.nearest_buried_treasure(g, from, radius)
}
/// The unnumbered map an explorer map of `item` found from `from` shows:
/// its target marked on a biome preview. Drawing the preview samples
/// 16,384 biomes, so workers do it for fresh chunks' chests
/// ([`super::loot::RolledChest`]).
/// [`explorer_map`] for a rolled stack: an abandoned camp map's destination
/// rides in its `entity_data` (v0.16 Track D).
pub fn explorer_map_stack(g: &Generator, from: IVec3, stack: Stack, radius: i32) -> Option<MapData> {
    if stack.item == super::camp_maps::CAMP_MAP {
        let i = (stack.entity_data as usize).checked_sub(1).filter(|&i| i < super::camp_maps::DESTINATIONS.len())?;
        let biome = super::camp_maps::DESTINATIONS[i].0;
        let start = super::camp_maps::locate(g, from, biome, radius, &|_| false)?;
        return Some(explorer_data(g, IVec3::new(start.x * 16, 0, start.y * 16), stack.item));
    }
    explorer_map(g, from, stack.item, radius)
}

pub fn explorer_map(g: &Generator, from: IVec3, item: Item, radius: i32) -> Option<MapData> {
    let target = locate(g, from, item, radius)?;
    Some(explorer_data(g, target, item))
}

/// An explorer map of `item` centred on `target` with its biome preview and
/// target decoration (`MapItem.applyNewSavedData` at zoom 2, or 1 for
/// buried treasure; `renderBiomePreviewMap`; `addTargetDecoration`).
fn explorer_data(g: &Generator, target: IVec3, item: Item) -> MapData {
    let mut data = MapData::fresh(
        target.x,
        target.z,
        if item == Item::BURIED_TREASURE_MAP { 1 } else { 2 },
        g.dimension,
        true,
        true,
    );
    data.biome_preview(|x, z| {
        let biome = g.biome_at(IVec3::new(x, super::terrain::SEA_LEVEL, z));
        biome.is_watery() || biome.is_swamp()
    });
    let kind = match super::explorer_maps::get(item) {
        Some(m) => m.decoration.to_owned(),
        None if item == super::camp_maps::CAMP_MAP => super::camp_maps::DECORATION.to_owned(),
        None => item.name().replace(' ', "_"),
    };
    data.decorations.push(Decoration {
        kind,
        x: target.x as f64,
        z: target.z as f64,
        rotation: 180.0,
        name: StackName::default(),
    });
    data
}

pub fn locate(g: &Generator, from: IVec3, item: Item, radius: i32) -> Option<IVec3> {
    match item {
        Item::OCEAN_MONUMENT_MAP => g.temples.locate_rings(g, &[Kind::Monument], from, radius),
        Item::JUNGLE_PYRAMID_MAP => g.temples.locate_rings(g, &[Kind::JungleTemple], from, radius),
        Item::SWAMP_HUT_MAP => g.temples.locate_rings(g, &[Kind::SwampHut], from, radius),
        Item::BURIED_TREASURE_MAP => buried_treasure(g, from, radius),
        // v0.15 Track F: searched without references here (workers);
        // `MapStorage::explorer` and `World::number_maps` apply them.
        i if super::explorer_maps::is_explorer(i) => {
            super::explorer_maps::locate(g, from, i, radius, &|_, _| false).map(|s| IVec3::new(s.x * 16, 0, s.y * 16))
        }
        // `on_buried_trial_chambers_maps`; `search_radius` is in chunks.
        super::trial::TRIAL_CHAMBERS_MAP => {
            g.trial_chambers.nearest(g, glam::IVec2::new(from.x, from.z), radius.saturating_mul(16))
        }
        Item::DESERT_VILLAGE_MAP
        | Item::PLAINS_VILLAGE_MAP
        | Item::SAVANNA_VILLAGE_MAP
        | Item::SNOWY_VILLAGE_MAP
        | Item::TAIGA_VILLAGE_MAP => {
            let style = match item {
                Item::DESERT_VILLAGE_MAP => Style::Desert,
                Item::PLAINS_VILLAGE_MAP => Style::Plains,
                Item::SAVANNA_VILLAGE_MAP => Style::Savanna,
                Item::SNOWY_VILLAGE_MAP => Style::Snowy,
                _ => Style::Taiga,
            };
            g.villages.locate_style(g, from, style, radius)
        }
        _ => None,
    }
}
/// Java's frame marker rotation: `Direction.get2DDataValue() * 90` for the
/// way the frame faces (south 0, west 90, north 180, east 270; floors and
/// ceilings -90).
pub fn frame_rotation(facing: IVec3) -> f32 {
    match (facing.x, facing.z) {
        (0, 1) => 0.0,
        (-1, 0) => 90.0,
        (0, -1) => 180.0,
        (1, 0) => 270.0,
        _ => -90.0,
    }
}

/// Decoration kinds `MapDecorationType.showOnItemFrame` hides on a framed
/// map: the player markers and the red and blue markers.
pub fn hidden_on_frames(kind: &str) -> bool {
    matches!(kind, "player" | "player_off_map" | "player_off_limits" | "red_marker" | "blue_marker")
}

impl MapStorage {
    /// Java's frame markers (`MapItemSavedData.tickCarriedBy` with a frame,
    /// every 10 ticks, and `removedFromFrame`): each framed map that tracks
    /// position marks its frame with a `frame` decoration at the frame's
    /// block x and z, turned the way the frame faces; a marker whose frame
    /// no longer holds the map goes, once its column is loaded to tell.
    /// `frames` lists every frame in `dimension` holding a map: id, cell
    /// and facing.
    pub fn sync_frames(
        &mut self,
        frames: &[(u32, IVec3, IVec3)],
        dimension: Dimension,
        loaded: impl Fn(i32, i32) -> bool,
    ) {
        for (&id, map) in self.maps.iter_mut() {
            if map.dimension != dimension {
                continue;
            }
            let want: Vec<Decoration> = frames
                .iter()
                .filter(|f| f.0 == id && map.tracking)
                .map(|&(_, cell, facing)| Decoration {
                    kind: "frame".into(),
                    x: f64::from(cell.x),
                    z: f64::from(cell.z),
                    rotation: frame_rotation(facing),
                    name: StackName::default(),
                })
                .collect();
            map.decorations.retain(|d| d.kind != "frame" || want.contains(d) || !loaded(d.x as i32, d.z as i32));
            for w in want {
                if !map.decorations.contains(&w) {
                    map.decorations.push(w);
                }
            }
        }
    }
}

impl World {
    /// [`MapStorage::sync_frames`] for this world's dimension.
    pub fn sync_frame_markers(&mut self, frames: &[(u32, IVec3, IVec3)]) {
        let dimension = self.generator.dimension;
        let mut storage = std::mem::take(&mut self.maps);
        storage.sync_frames(frames, dimension, |x, z| self.column_loaded(x, z));
        self.maps = storage;
    }

    pub fn tick_map(&mut self, stack: Stack, pos: DVec3, player: u64) {
        let Some(id) = stack.map_id else { return };
        if self.maps.maps.get(&id).is_none_or(|m| m.locked || m.dimension != self.generator.dimension) {
            return;
        }
        let mut storage = std::mem::take(&mut self.maps);
        let step = storage.steps.entry((id, player)).or_default();
        *step = step.wrapping_add(1);
        if let Some(map) = storage.maps.get_mut(&id)
            && map.dimension == self.generator.dimension
        {
            // R15c: the columns sampled, for `checkBanners` (not on a
            // ceiling map, whose update never calls it).
            let mut sampled = Vec::new();
            let nether = self.generator.dimension == Dimension::Nether;
            let column = |x: i32, z: i32| {
                if !self.column_loaded(x, z) {
                    return None;
                }
                let Some(mut y) = self.world_surface_height(x, z) else {
                    return Some((block_color(Block::BEDROCK), self.generator.dimension.min_y(), 0));
                };
                let mut b = self.get_block(IVec3::new(x, y, z))?;
                while block_color(b) == 0 && y > self.generator.dimension.min_y() {
                    y -= 1;
                    b = self.get_block(IVec3::new(x, y, z))?;
                }
                let mut depth = 0;
                let fluid = b.is_water() || b.is_waterlogged() || b.is_lava();
                if fluid {
                    let mut sy = y - 1;
                    loop {
                        depth += 1;
                        let below = self.get_block(IVec3::new(x, sy, z))?;
                        sy -= 1;
                        if sy <= self.generator.dimension.min_y()
                            || !(below.is_water() || below.is_waterlogged() || below.is_lava())
                        {
                            break;
                        }
                    }
                }
                let color = if fluid && !super::mount_states::face_sturdy(b, IVec3::Y) {
                    if b.is_lava() { 4 } else { 12 }
                } else {
                    block_color(b)
                };
                Some((color, y, depth))
            };
            map.update(pos, *step, |x, z| {
                let sample = column(x, z);
                if sample.is_some() && !nether {
                    sampled.push((x, z));
                }
                sample
            });
            map.check_banners(&sampled, |p| {
                let banner = self.get_block(p).and_then(|b| super::colour_blocks::banner::decode(b.0))?;
                Some((banner.colour, self.banner_entity(p).map_or_else(StackName::default, |e| e.name)))
            });
        }
        self.maps = storage;
    }
}

/// Exact common materials; the fixture covers constant Java registrations.
/// Unknown/state-dependent blocks are explicitly listed as gaps in the record.
pub fn block_color(b: Block) -> u8 {
    if b == Block::AIR {
        return 0;
    }
    if b.is_water() {
        return 12;
    }
    if matches!(b, Block::GRASS | Block::SNOWY_GRASS) {
        return 1;
    }
    const DYE: [u8; 16] = [8, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29];
    if let Some(c) = b.wool_color().or_else(|| b.carpet_color()) {
        return DYE[c as usize];
    }
    if let Some(c) = b.bed_color() {
        return if b.is_bed_head() { 3 } else { DYE[c as usize] };
    }
    if let Some(c) = b.stained_terracotta_color() {
        return 36 + c as u8;
    }
    // v1.9 Track 1: Java 26.4's ice, snow and calcite bricks and calcite's
    // forms.
    if let Some(c) = super::ice_calcite::map_color(b) {
        return c;
    }
    // Icicles, ice crystals and brittle ice.
    if let Some(c) = super::ice_blocks::map_color(b) {
        return c;
    }
    let name = match b.name() {
        "block of gold" => "gold block",
        "block of iron" => "iron block",
        "block of diamond" => "diamond block",
        "block of emerald" => "emerald block",
        "block of lapis lazuli" => "lapis block",
        "block of coal" => "coal block",
        "block of quartz" => "quartz block",
        "block of copper" => "copper block",
        "block of raw iron" => "raw iron block",
        "block of raw gold" => "raw gold block",
        "block of raw copper" => "raw copper block",
        "block of amethyst" => "amethyst block",
        "block of bamboo" => "bamboo block",
        "block of netherite" => "netherite block",
        n => n,
    };
    #[derive(Clone, Copy)]
    enum Rule {
        Fixed(u8),
        Axis(u8, u8),
        Bed(u8),
        Waterlogged(u8),
    }
    static COLORS: std::sync::OnceLock<BTreeMap<String, Rule>> = std::sync::OnceLock::new();
    let colors = COLORS.get_or_init(|| {
        let v: Value = serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/map_colors.json")).unwrap();
        v["blocks"]
            .as_object()
            .unwrap()
            .iter()
            .filter_map(|(k, v)| {
                let rule = if let Some(c) = v.as_u64() {
                    Rule::Fixed(c as u8)
                } else if let Some(a) = v["axis"].as_array() {
                    Rule::Axis(a[0].as_u64()? as u8, a[1].as_u64()? as u8)
                } else if let Some(c) = v["bed"].as_u64() {
                    Rule::Bed(c as u8)
                } else {
                    Rule::Waterlogged(v["waterlogged"].as_u64()? as u8)
                };
                Some((k.replace('_', " "), rule))
            })
            .collect()
    });
    if let Some(&rule) = colors.get(name) {
        return match rule {
            Rule::Fixed(c) => c,
            Rule::Axis(top, side) => {
                if super::wood::axis(b).unwrap_or(0) == 0 {
                    top
                } else {
                    side
                }
            }
            Rule::Bed(c) => {
                if b.is_bed_head() {
                    3
                } else {
                    c
                }
            }
            Rule::Waterlogged(c) => {
                if b.is_waterlogged() {
                    12
                } else {
                    c
                }
            }
        };
    }
    if name.contains("copper") {
        return if name.contains("oxidized") {
            55
        } else if name.contains("weathered") {
            56
        } else if name.contains("exposed") {
            44
        } else {
            15
        };
    }
    match name {
        "grass block" | "slime block" => 1,
        "sand" | "sandstone" | "end stone" | "birch planks" => 2,
        "lava" | "tnt" | "redstone block" => 4,
        "ice" | "packed ice" | "blue ice" => 5,
        "iron block" | "iron door" | "anvil" => 6,
        "snow" | "snow block" | "white wool" => 8,
        "clay" => 9,
        "dirt" | "coarse dirt" | "farmland" | "granite" => 10,
        "oak planks" | "planks" | "oak log" | "log" | "bookshelf" | "chest" => 13,
        "quartz block" | "diorite" | "sea lantern" => 14,
        "gold block" => 30,
        "diamond block" => 31,
        "lapis block" => 32,
        "emerald block" => 33,
        "podzol" | "spruce planks" => 34,
        "netherrack" | "nether bricks" | "magma block" => 35,
        "deepslate" | "cobbled deepslate" => 59,
        "raw iron block" => 60,
        "glow lichen" => 61,
        // R7 (GEN-06): the fixture's last null besides the weathering
        // copper above: Java registers wheat with `MapColor.PLANT`.
        "wheat crops" => 7,
        _ if name.contains("leaves") || name.contains("grass") || name.contains("fern") || name.contains("vine") => 7,
        _ if name.contains("glass") && !name.contains("stained") || name.contains("torch") || name == "barrier" => 0,
        _ => 11,
    }
}

pub const BASE_COLORS: [u32; 62] = [
    0, 8368696, 16247203, 13092807, 16711680, 10526975, 10987431, 31744, 16777215, 10791096, 9923917, 7368816, 4210943,
    9402184, 16776437, 14188339, 11685080, 6724056, 15066419, 8375321, 15892389, 5000268, 10066329, 5013401, 8339378,
    3361970, 6704179, 6717235, 10040115, 1644825, 16445005, 6085589, 4882687, 55610, 8476209, 7340544, 13742497,
    10441252, 9787244, 7367818, 12223780, 6780213, 10505550, 3746083, 8874850, 5725276, 8014168, 4996700, 4993571,
    5001770, 9321518, 2430480, 12398641, 9715553, 6035741, 1474182, 3837580, 5647422, 1356933, 6579300, 14200723,
    8365974,
];
pub fn rgba(packed: u8) -> [u8; 4] {
    if packed / 4 == 0 {
        return [0, 0, 0, 0];
    }
    let Some(&rgb) = BASE_COLORS.get((packed / 4) as usize) else { return [0; 4] };
    let m = [180, 220, 255, 135][(packed & 3) as usize];
    [(((rgb >> 16) & 255) * m / 255) as u8, (((rgb >> 8) & 255) * m / 255) as u8, ((rgb & 255) * m / 255) as u8, 255]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::{stack_from_str, stack_to_string};
    #[test]
    fn java_centres_snap_across_negative_boundaries_and_scale() {
        for (x, scale, center) in
            [(0, 0, 0), (-64, 0, 0), (-65, 0, -128), (64, 0, 128), (0, 2, 192), (-65, 2, -320), (511, 2, 704)]
        {
            let m = MapData::fresh(x, x, scale, Dimension::Overworld, true, false);
            assert_eq!(m.center, IVec2::splat(center), "{x} scale {scale}");
            let scaled = m.scaled();
            assert_eq!(scaled.scale, (scale + 1).min(4));
            assert!(scaled.colors.iter().all(|&c| c == 0));
        }
    }
    /// The fixture's null entries (R7): every weathering copper block takes
    /// its age's colour (`WeatheringCopper`: orange, light grey terracotta,
    /// warped stem, warped nylium) and wheat is `PLANT`.
    /// R7b: Java's `MapId` tooltip lines: the id on an unnamed map, the
    /// lock, and with advanced tooltips the scale and level (a scaling
    /// result shows the scale it will have).
    #[test]
    fn map_tooltips_follow_javas_map_id_lines() {
        let mut storage = MapStorage::default();
        let stack = storage.create(MapData::fresh(0, 0, 1, Dimension::Overworld, true, false), Item::FILLED_MAP);
        let id = stack.map_id.unwrap();
        let data = storage.maps.get(&id).cloned();
        assert_eq!(tooltip_lines(&stack, data.as_ref(), false), vec![format!("Id #{id}")]);
        assert_eq!(
            tooltip_lines(&stack, data.as_ref(), true),
            vec![format!("Id #{id}"), "Scaling at 1:2".to_owned(), "(Level 1/4)".to_owned()]
        );
        assert_eq!(tooltip_lines(&stack, None, false), vec!["Unknown Map".to_owned()]);
        let scaling = Stack { entity_data: POST_SCALE, ..stack };
        assert_eq!(
            tooltip_lines(&scaling, data.as_ref(), true),
            vec!["Scaling at 1:4".to_owned(), "(Level 2/4)".to_owned()]
        );
        let mut locked = data.clone().unwrap();
        locked.locked = true;
        assert_eq!(tooltip_lines(&stack, Some(&locked), false), vec![format!("Id #{id}"), "Locked".to_owned()]);
        let named = stack.with_name("Home").unwrap();
        assert!(tooltip_lines(&named, data.as_ref(), false).is_empty());
        assert!(tooltip_lines(&Stack::new(Item::MAP, 1), None, false).is_empty());
    }

    #[test]
    fn null_fixture_entries_take_javas_colours() {
        assert_eq!(block_color(Block::wheat(0)), 7);
        assert_eq!(block_color(Block::wheat(7)), 7);
        for (name, colour) in [
            ("copper block", 15),
            ("exposed copper", 44),
            ("weathered cut copper stairs", 56),
            ("oxidized copper bulb", 55),
            ("waxed weathered copper door", 56),
        ] {
            if let Some(b) = Block::from_name(name) {
                assert_eq!(block_color(b), colour, "{name}");
            }
        }
    }
    #[test]
    fn colors_use_java_palette_and_brightness() {
        assert_eq!(rgba(12 * 4 + 2), [64, 64, 255, 255]);
        assert_eq!(rgba(12 * 4), [45, 45, 180, 255]);
        assert_eq!(rgba(0), [0; 4]);
        assert_eq!(block_color(Block::WATER), 12);
        assert_eq!(block_color(Block::STONE), 11);
        assert_eq!(block_color(Block::GRASS), 1);
        assert_eq!(block_color(Block::SNOWY_GRASS), 1);
        assert_eq!(block_color(Block::GOLD_BLOCK), 30);
        assert_eq!(block_color(Block::AIR), 0);
    }
    /// R15c (AUT-04c): `toggleBanner` adds and removes a banner's marker
    /// inside the map's area only, a banner of another colour at the block
    /// replaces it, the markers save, and `checkBanners` drops the marker of
    /// a banner gone from a sampled column.
    #[test]
    fn banners_toggle_markers_that_save_and_go_with_their_banner() {
        let mut m = MapData::fresh(0, 0, 0, Dimension::Overworld, true, false);
        let pos = IVec3::new(10, 70, -5);
        assert!(m.toggle_banner(pos, 14, StackName::default()));
        let red =
            Decoration { kind: "banner_red".into(), x: 10.5, z: -4.5, rotation: 180.0, name: StackName::default() };
        assert_eq!(m.decorations, vec![red.clone()]);
        assert_eq!(m.decoration_view(&red).map(|v| v.2), Some(8), "turned 180°");
        assert!(m.toggle_banner(pos, 11, StackName::default()));
        assert_eq!(m.banners, vec![MapBanner { pos, colour: 11, name: StackName::default() }]);
        assert_eq!(m.decorations.iter().map(|d| d.kind.as_str()).collect::<Vec<_>>(), ["banner_blue"]);
        assert!(!m.toggle_banner(IVec3::new(200, 70, 0), 1, StackName::default()), "outside the map");
        let mut storage = MapStorage::default();
        let stack = storage.create(m.clone(), Item::FILLED_MAP);
        let loaded = MapStorage::load(&storage.serialize()).unwrap();
        assert_eq!(loaded.maps[&stack.map_id.unwrap()], m);
        assert!(m.toggle_banner(pos, 11, StackName::default()), "toggled off");
        assert!(m.banners.is_empty() && m.decorations.is_empty());
        assert!(m.toggle_banner(pos, 11, StackName::default()));
        m.check_banners(&[(10, -5)], |_| Some((11, StackName::default())));
        assert_eq!(m.banners.len(), 1, "still there");
        m.check_banners(&[(0, 0)], |_| None);
        assert_eq!(m.banners.len(), 1, "its column wasn't sampled");
        m.check_banners(&[(10, -5)], |_| None);
        assert!(m.banners.is_empty() && m.decorations.is_empty());
    }

    /// v1.1 Track 1 (AUT-04c): a named banner's marker carries its custom
    /// name (`MapBanner.fromWorld`), which saves with the map and the
    /// marker; toggling a renamed banner replaces its marker, and
    /// `checkBanners` drops the marker of a banner renamed since (Java
    /// compares the whole `MapBanner`). Older saves have no names.
    #[test]
    fn banner_markers_carry_the_banners_name() {
        let mut m = MapData::fresh(0, 0, 0, Dimension::Overworld, true, false);
        let pos = IVec3::new(10, 70, -5);
        let home = StackName::new("Home").unwrap();
        assert!(m.toggle_banner(pos, 14, home));
        assert_eq!(m.banners, vec![MapBanner { pos, colour: 14, name: home }]);
        assert_eq!(m.decorations[0].name, home);
        let mut storage = MapStorage::default();
        let stack = storage.create(m.clone(), Item::FILLED_MAP);
        let text = storage.serialize();
        assert!(text.contains(r#"[10,70,-5,14,"Home"]"#), "{text}");
        assert_eq!(MapStorage::load(&text).unwrap().maps[&stack.map_id.unwrap()], m);
        // A save from before names: four elements, no name.
        let old = text.replace(r#",14,"Home"]"#, ",14]").replace(r#",180.0,"Home"]"#, ",180.0]");
        let old = MapStorage::load(&old).unwrap().maps[&stack.map_id.unwrap()].clone();
        assert_eq!(old.banners[0].name, StackName::default());
        assert_eq!(old.decorations[0].name, StackName::default());
        // Renamed: the same colour with another name replaces the marker.
        let away = StackName::new("Away").unwrap();
        assert!(m.toggle_banner(pos, 14, away));
        assert_eq!((m.banners.len(), m.decorations.len()), (1, 1));
        assert_eq!(m.decorations[0].name, away);
        m.check_banners(&[(10, -5)], |_| Some((14, away)));
        assert_eq!(m.banners.len(), 1, "unchanged");
        m.check_banners(&[(10, -5)], |_| Some((14, StackName::default())));
        assert!(m.banners.is_empty() && m.decorations.is_empty(), "renamed since: dropped");
    }

    /// v1.1 Track 1 (AUT-04c): `MapRenderer.render`'s name placement and
    /// `Font`'s background box.
    #[test]
    fn marker_names_are_placed_as_javas_map_renderer() {
        // A short name: Java's largest scale, 6/9.
        let w = crate::font::width("Home") as f32;
        let l = NameLayout::new("Home", 64.0, 40.0).unwrap();
        let s = (25.0 / w).min(6.0 / 9.0);
        assert_eq!(l.scale, s);
        assert_eq!((l.x, l.y), (64.0 - w * s / 2.0, 44.0));
        assert_eq!(l.background(), [l.x - s, l.y - s, l.x + w * s, l.y + 9.0 * s]);
        // A long name shrinks to 25 map pixels across.
        let long = "A banner with a long name";
        let l = NameLayout::new(long, 0.0, 0.0).unwrap();
        assert!((l.width * l.scale - 25.0).abs() < 1e-4);
        assert!(l.glyphs(long).all(|[x, _, w, _]| x >= -12.5 - 1e-4 && x + w <= 12.5 + 1e-4));
        assert!(NameLayout::new("", 0.0, 0.0).is_none());
        assert_eq!(NAME_BACKGROUND_ALPHA, 128.0 / 255.0);
    }

    #[test]
    fn maps_and_stack_components_reload_and_old_stack_strings_still_load() {
        let mut storage = MapStorage::default();
        let mut map = MapData::fresh(-200, 350, 2, Dimension::Overworld, true, true);
        map.colors[8123] = 255;
        map.decorations.push(Decoration {
            kind: "target_x".into(),
            x: -200.0,
            z: 350.0,
            rotation: 180.0,
            name: StackName::default(),
        });
        let stack = storage.create(map, Item::JUNGLE_PYRAMID_MAP);
        let loaded = MapStorage::load(&storage.serialize()).unwrap();
        assert_eq!(loaded, storage);
        assert_eq!(stack_from_str(&stack_to_string(Some(stack))), Some(Some(stack)));
        let second = Stack { map_id: Some(1), ..stack };
        assert!(!stack.stacks_with(&second));
        assert_eq!(stack_from_str("256:2"), Some(Some(Stack::new(Item(256), 2))));
        assert_eq!(stack_from_str("1256:1"), Some(Some(Stack::new(Item::FILLED_MAP, 1))));
        assert!(MapStorage::load("{}").is_none());
    }
    #[test]
    fn update_shades_water_depth_and_height_changes() {
        let mut map = MapData::fresh(0, 0, 0, Dimension::Overworld, true, false);
        map.update(DVec3::ZERO, 1, |x, z| {
            Some((if x < 0 { 12 } else { 11 }, if z > 0 { 70 } else { 64 }, if x < -8 { 12 } else { 1 }))
        });
        assert_eq!(map.colors[64 * 128 + 40], 12 * 4, "deep water is low brightness");
        assert_eq!(map.colors[64 * 128 + 60], 12 * 4 + 2, "shallow water is high brightness");
        assert_eq!(map.colors[65 * 128 + 70], 11 * 4 + 2, "six-block rise is high brightness");
        assert_eq!(map.colors[66 * 128 + 70], 11 * 4 + 1, "level ground is normal brightness");
    }
    #[test]
    fn update_skips_missing_columns_and_locked_maps() {
        let mut m = MapData::fresh(0, 0, 2, Dimension::Overworld, true, false);
        m.update(DVec3::new(192.0, 0.0, 192.0), 1, |_, _| None);
        assert!(m.colors.iter().all(|&c| c == 0));
        m.locked = true;
        m.update(DVec3::ZERO, 1, |_, _| panic!("locked map sampled world"));
    }
    #[test]
    fn biome_preview_draws_coasts_and_leaves_inland_transparent() {
        let mut m = MapData::fresh(0, 0, 2, Dimension::Overworld, true, true);
        m.biome_preview(|x, _| x < 192);
        assert_eq!(m.colors[64 * 128 + 64], 26 * 4 + 3);
        assert_eq!(m.colors[64 * 128 + 65], 0);
        assert_eq!(m.colors[64 * 128 + 62] / 4, 15);
        assert_eq!(m.colors[0], 0);
    }
    #[test]
    fn explorer_points_at_the_java_ring_search_result() {
        let g = Generator::new(42);
        let mut storage = MapStorage::default();
        let expected = g.temples.locate_rings(&g, &[Kind::SwampHut], IVec3::ZERO, 50).unwrap();
        let stack = storage.explorer(&g, IVec3::ZERO, Item::SWAMP_HUT_MAP, 50).unwrap();
        let m = &storage.maps[&stack.map_id.unwrap()];
        assert_eq!(m.scale, 2);
        assert_eq!((m.decorations[0].x, m.decorations[0].z), (expected.x as f64, expected.z as f64));
        assert_eq!(m.center, MapData::fresh(expected.x, expected.z, 2, Dimension::Overworld, true, true).center);
        let treasure = g.buried_treasure.nearest_buried_treasure(&g, IVec3::ZERO, 50).unwrap();
        let stack = storage.explorer(&g, IVec3::ZERO, Item::BURIED_TREASURE_MAP, 50).unwrap();
        let m = &storage.maps[&stack.map_id.unwrap()];
        assert_eq!(m.scale, 1);
        assert_eq!((m.decorations[0].x, m.decorations[0].z), (treasure.x as f64, treasure.z as f64));
        let legacy = Generator::with_generation(42, Dimension::Overworld, super::super::terrain::Generation::V2);
        assert!(storage.explorer(&legacy, IVec3::ZERO, Item::BURIED_TREASURE_MAP, 50).is_none());
    }
    #[test]
    fn cartography_copies_zooms_and_locks_like_java() {
        let mut storage = MapStorage::default();
        let mut data = MapData::fresh(100, -40, 0, Dimension::Overworld, true, false);
        data.colors[5000] = 77;
        let map = storage.create(data, Item::FILLED_MAP);
        let paper = Stack::new(Item::PAPER, 1);
        let pane = Stack::new(Block::GLASS_PANE, 1);
        assert_eq!(
            storage.cartography_result(Some(map), Some(Stack::new(Item::MAP, 1))),
            Some(Stack { count: 2, ..map })
        );
        let mut zoomed = storage.cartography_result(Some(map), Some(paper)).unwrap();
        storage.post_process(&mut zoomed);
        assert_ne!(zoomed.map_id, map.map_id, "a zoomed map is a new map");
        assert_eq!(zoomed.entity_data, 0);
        let c = storage.maps[&map.map_id.unwrap()].center;
        let z = &storage.maps[&zoomed.map_id.unwrap()];
        // `scaled` snaps the old centre to the wider grid.
        assert_eq!((z.scale, z.locked, z.center), (1, false, map_center(c.x, c.y, 1)));
        assert!(z.colors.iter().all(|&c| c == 0), "a zoomed-out map starts blank");
        let mut locked = storage.cartography_result(Some(map), Some(pane)).unwrap();
        storage.post_process(&mut locked);
        let l = &storage.maps[&locked.map_id.unwrap()];
        assert!(l.locked);
        assert_eq!(l.colors[5000], 77, "a locked copy keeps the image");
        assert_eq!(storage.cartography_result(Some(locked), Some(pane)), None, "already locked");
        assert_eq!(storage.cartography_result(Some(locked), Some(paper)), None, "locked maps don't zoom");
        let mut far = Stack { map_id: zoomed.map_id, ..map };
        for _ in 0..3 {
            far = storage.cartography_result(Some(far), Some(paper)).unwrap();
            storage.post_process(&mut far);
        }
        assert_eq!(storage.maps[&far.map_id.unwrap()].scale, MAX_SCALE);
        assert_eq!(storage.cartography_result(Some(far), Some(paper)), None, "scale 4 is the widest");
        // Explorer maps lock and copy but don't zoom (`#extendable_maps`).
        let explorer =
            storage.create(MapData::fresh(0, 0, 2, Dimension::Overworld, true, true), Item::OCEAN_MONUMENT_MAP);
        assert_eq!(storage.cartography_result(Some(explorer), Some(paper)), None);
        assert!(storage.cartography_result(Some(explorer), Some(pane)).is_some());
        let reloaded = MapStorage::load(&storage.serialize()).unwrap();
        assert!(reloaded.maps[&locked.map_id.unwrap()].locked, "locks survive saving");
    }

    fn map_center(x: i32, z: i32, scale: u8) -> IVec2 {
        MapData::fresh(x, z, scale, Dimension::Overworld, true, false).center
    }

    #[test]
    fn map_recipe_and_cloning_keep_the_id_and_name() {
        let mut grid = crate::crafting::Grid::new(3);
        for s in &mut grid.cells {
            *s = Some(Stack::new(Item::PAPER, 1));
        }
        grid.cells[4] = Some(Stack::new(Item::COMPASS, 1));
        assert_eq!(grid.result(), Some(Stack::new(Item::MAP, 1)));
        let original = Stack { map_id: Some(74), ..Stack::new(Item::OCEAN_MONUMENT_MAP, 1) };
        grid.cells = [None; 9];
        grid.cells[1] = Some(original);
        grid.cells[3] = Some(Stack::new(Item::MAP, 2));
        grid.cells[7] = Some(Stack::new(Item::MAP, 1));
        assert_eq!(grid.result(), Some(Stack { count: 3, ..original }));
        grid.cells[8] = Some(original);
        assert_eq!(grid.result(), None);
    }
}

// Mth.sin quantizes radians into Java's 65536-entry sine table.
fn java_sin(angle: f32) -> f32 {
    let i = (angle * 10430.378_f32) as i32 & 65535;
    ((i as f64) * std::f64::consts::TAU / 65536.0).sin() as f32
}

#[cfg(test)]
mod storage_tests {
    use super::*;
    #[test]
    fn world_folder_roundtrip_keeps_images_and_stack_ids() {
        use super::super::storage::{LevelInfo, Storage};
        let unique = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("target/maps-save-test-{}-{unique}", std::process::id()));
        let storage = Storage::new(&dir);
        let mut maps = MapStorage::default();
        let mut data = MapData::fresh(-65, 400, 2, Dimension::Overworld, true, true);
        data.colors[1234] = 50;
        let stack = maps.create(data, Item::FILLED_MAP);
        let mut inventory = crate::inventory::Inventory::default();
        inventory.slots[0] = Some(stack);
        let props = BTreeMap::from([("maps".into(), maps.serialize()), ("inventory".into(), inventory.serialize())]);
        storage.save_level(&LevelInfo { seed: 42, player: None, props }).unwrap();
        let loaded = storage.load_level().unwrap();
        assert_eq!(MapStorage::load(&loaded.props["maps"]).unwrap(), maps);
        assert_eq!(crate::inventory::Inventory::deserialize(&loaded.props["inventory"]).unwrap(), inventory);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn map_sampling_work_stays_bounded_at_every_scale_and_updates_stripes() {
        for scale in 0..=4 {
            let mut m = MapData::fresh(0, 0, scale, Dimension::Overworld, true, false);
            let p = DVec3::new(m.center.x as f64, 64.0, m.center.y as f64);
            let mut first = 0;
            m.update(p, 1, |_, _| {
                first += 1;
                Some((11, 64, 0))
            });
            assert!(first <= 70000, "scale {scale}: {first}");
            let mut next = 0;
            m.update(p, 1, |_, _| {
                next += 1;
                Some((11, 64, 0))
            });
            assert!(next < first, "unchanged columns stop propagation");
        }
    }
    #[test]
    fn player_decorations_clamp_and_use_tracking_limits() {
        let mut m = MapData::fresh(0, 0, 0, Dimension::Overworld, true, false);
        let mut d = Decoration { kind: "player".into(), x: 0.0, z: 0.0, rotation: 90.0, name: StackName::default() };
        assert_eq!(m.decoration_view(&d), Some((64.0, 64.0, 4, false)));
        d.rotation = -80.0;
        assert_eq!(
            m.decoration_view(&d).unwrap().2,
            13,
            "negative Java yaw must quantize before the glyph basis changes"
        );
        d.rotation = 90.0;
        d.x = -100.0;
        assert_eq!(m.decoration_view(&d), Some((0.0, 64.0, 4, true)));
        d.x = 320.0;
        assert_eq!(m.decoration_view(&d), None);
        m.unlimited = true;
        assert_eq!(m.decoration_view(&d), Some((127.5, 64.0, 4, true)));
    }
}

#[cfg(test)]
mod frame_tests {
    use super::*;

    /// v1.0 Track 8 (BLD-05b): a framed map marks its frame like Java's
    /// `frame` decoration, drops the marker when the map leaves the frame,
    /// keeps markers of frames in unloaded columns, and saves them.
    #[test]
    fn framed_maps_mark_their_frames_and_save_the_markers() {
        let mut storage = MapStorage::default();
        let stack = storage.create(MapData::fresh(0, 0, 0, Dimension::Overworld, true, false), Item::FILLED_MAP);
        let id = stack.map_id.unwrap();
        let untracked = storage.create(MapData::fresh(0, 0, 0, Dimension::Overworld, false, false), Item::FILLED_MAP);
        let cell = IVec3::new(10, 64, -5);
        let frames = [(id, cell, IVec3::NEG_Z), (untracked.map_id.unwrap(), cell, IVec3::NEG_Z)];
        storage.sync_frames(&frames, Dimension::Overworld, |_, _| true);
        let marker = Decoration { kind: "frame".into(), x: 10.0, z: -5.0, rotation: 180.0, name: StackName::default() };
        assert_eq!(storage.maps[&id].decorations, vec![marker.clone()]);
        assert!(storage.maps[&untracked.map_id.unwrap()].decorations.is_empty(), "no markers without tracking");
        // Synced again: still one marker.
        storage.sync_frames(&frames, Dimension::Overworld, |_, _| true);
        assert_eq!(storage.maps[&id].decorations.len(), 1);
        // Saved and loaded with the map.
        let loaded = MapStorage::load(&storage.serialize()).unwrap();
        assert_eq!(loaded.maps[&id].decorations, vec![marker.clone()]);
        // Other dimensions' frames leave it alone; an unloaded column keeps it.
        storage.sync_frames(&[], Dimension::Nether, |_, _| true);
        storage.sync_frames(&[], Dimension::Overworld, |_, _| false);
        assert_eq!(storage.maps[&id].decorations, vec![marker]);
        // Taken out of the frame (column loaded): the marker goes.
        storage.sync_frames(&[], Dimension::Overworld, |_, _| true);
        assert!(storage.maps[&id].decorations.is_empty());
        // Java's rotations by facing; floors and ceilings get -90.
        for (f, r) in
            [(IVec3::Z, 0.0), (IVec3::NEG_X, 90.0), (IVec3::NEG_Z, 180.0), (IVec3::X, 270.0), (IVec3::Y, -90.0)]
        {
            assert_eq!(frame_rotation(f), r);
        }
        assert!(hidden_on_frames("player") && !hidden_on_frames("frame") && !hidden_on_frames("target_x"));
    }
}

#[cfg(test)]
mod performance_tests {
    use super::*;
    use std::sync::Arc;
    #[test]
    fn other_dimension_and_locked_maps_do_not_advance_the_update_stripe() {
        let mut world = World::new_headless(Arc::new(Generator::new(42)), Default::default(), 1);
        let stack = world.maps.create(MapData::fresh(0, 0, 0, Dimension::Nether, true, false), Item::FILLED_MAP);
        world.tick_map(stack, DVec3::ZERO, 1);
        assert!(world.maps.steps.is_empty());
        let data = world.maps.maps.get_mut(&0).unwrap();
        data.dimension = Dimension::Overworld;
        data.locked = true;
        world.tick_map(stack, DVec3::ZERO, 1);
        assert!(world.maps.steps.is_empty());
    }
    #[test]
    fn loaded_void_columns_use_java_bedrock_colour() {
        let g = Arc::new(Generator::new(42));
        let mut world = World::new_headless(g, Default::default(), 1);
        for z in -2..2 {
            for x in -2..2 {
                for y in Dimension::Overworld.chunk_rows() {
                    world.insert_chunk(
                        IVec3::new(x, y, z),
                        Arc::new(super::super::chunk::ChunkData::Uniform(Block::AIR)),
                        true,
                    );
                }
            }
        }
        let stack = world.maps.create(MapData::fresh(0, 0, 0, Dimension::Overworld, true, false), Item::FILLED_MAP);
        world.tick_map(stack, DVec3::ZERO, 1);
        assert_eq!(world.maps.maps[&0].colors[64 * 128 + 64], 11 * 4 + 1);
    }
    #[test]
    fn loaded_world_map_updates_have_bounded_work() {
        // A complete 128x128 loaded scene, built from the ordinary chunk API.
        // Timings are evidence, not flaky pass/fail thresholds.
        let g = Arc::new(Generator::new(42));
        let mut world = World::new_headless(g, Default::default(), 1);
        for z in -2..2 {
            for x in -2..2 {
                for y in Dimension::Overworld.chunk_rows() {
                    world.insert_chunk(
                        IVec3::new(x, y, z),
                        Arc::new(super::super::chunk::ChunkData::Uniform(if y < 2 {
                            Block::STONE
                        } else {
                            Block::AIR
                        })),
                        true,
                    );
                }
            }
        }
        let stack = world.maps.create(MapData::fresh(0, 0, 0, Dimension::Overworld, true, false), Item::FILLED_MAP);
        let start = std::time::Instant::now();
        world.tick_map(stack, DVec3::new(0.0, 65.0, 0.0), 1);
        let initial = start.elapsed();
        let start = std::time::Instant::now();
        for _ in 0..20 {
            world.tick_map(stack, DVec3::new(0.0, 65.0, 0.0), 1);
        }
        let steady = start.elapsed() / 20;
        assert!(world.maps.maps[&0].colors.iter().all(|&c| c / 4 == 11));
        eprintln!(
            "map update, seed 42, loaded 128x128 stone scene: first {:.3} ms, steady mean {:.3} ms/tick",
            initial.as_secs_f64() * 1000.0,
            steady.as_secs_f64() * 1000.0
        );
    }
}
