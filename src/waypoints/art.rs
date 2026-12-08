//! The locator bar's sprites, drawn here as original pixel art on Track
//! 7's reserved texture layers (5457..5489): the default style's four
//! dots, the bowtie, the two arrows' two frames each, the bar's
//! background, the dot of a style no pack has, and two dialog glyphs (the
//! warning sign and the checkbox's tick). The layers after those hold the
//! sprites resource packs' own styles name.
//!
//! A dot is 9 × 9 and an arrow 7 × 5 (`LocatorBar.DOT_SIZE`,
//! `ARROW_WIDTH`, `ARROW_HEIGHT`), each in the top-left corner of its
//! 16 × 16 layer; the bar draws that corner. Dots and arrows are white and
//! grey, since the bar multiplies them by the waypoint's colour.

use std::collections::BTreeMap;
use std::sync::{Arc, LazyLock, RwLock};

use super::Styles;

/// The track's reserved layers (`docs/architecture.md`, v1.8 Track 7).
pub const TEX: u16 = 5457;
pub const TEX_END: u16 = 5489;

/// `default_0` … `default_3`, nearest first.
pub const DEFAULT: u16 = TEX;
pub const BOWTIE: u16 = TEX + 4;
/// Up's two frames, then down's.
pub const ARROW_UP: u16 = TEX + 5;
pub const ARROW_DOWN: u16 = TEX + 7;
/// The bar's background: 12 × 5, drawn as a nine-slice (5 left, 5 right).
pub const BACKGROUND: u16 = TEX + 9;
/// The dot of a style or sprite no pack has (Java's missing texture).
pub const MISSING: u16 = TEX + 10;
/// Dialogs: the warning button's sign and the checkbox's tick.
pub const WARNING: u16 = TEX + 11;
pub const TICK: u16 = TEX + 12;
/// Sprites that packs' styles name, in the order the styles are read.
pub const PACK: u16 = TEX + 13;

const _: () = assert!(TEX == 5457 && TEX_END == 5489 && PACK < TEX_END);

/// The background's size and its nine-slice border (left and right).
pub const BACKGROUND_SIZE: (usize, usize) = (12, 5);
pub const BACKGROUND_BORDER: usize = 5;

const CLEAR: [u8; 4] = [0, 0, 0, 0];

/// Rows of a glyph: `#` the dark rim, `W` white, `w` light grey, `g` mid
/// grey, anything else clear.
fn glyph(rows: &[&str], x: usize, y: usize) -> [u8; 4] {
    let Some(c) = rows.get(y).and_then(|r| r.as_bytes().get(x)) else { return CLEAR };
    match c {
        b'#' => [56, 56, 56, 255],
        b'W' => [255, 255, 255, 255],
        b'w' => [214, 214, 214, 255],
        b'g' => [160, 160, 160, 255],
        _ => CLEAR,
    }
}

const DOTS: [[&str; 9]; 4] = [
    // Near: a 9 × 9 disc.
    [
        "..#####..",
        ".#WWWWw#.",
        "#WWWWWWw#",
        "#WWWWWWw#",
        "#WWWWWww#",
        "#WWWWwww#",
        "#Wwwwwwg#",
        ".#wwwgg#.",
        "..#####..",
    ],
    // A 7 × 7 disc.
    [
        ".........",
        "..#####..",
        ".#WWWWw#.",
        ".#WWWWw#.",
        ".#WWWww#.",
        ".#WWwwg#.",
        ".#wwwgg#.",
        "..#####..",
        ".........",
    ],
    // A 5 × 5 square.
    [
        ".........",
        ".........",
        "..#####..",
        "..#WWw#..",
        "..#Www#..",
        "..#wwg#..",
        "..#####..",
        ".........",
        ".........",
    ],
    // Far: a 3 × 3 speck.
    [
        ".........",
        ".........",
        ".........",
        "...###...",
        "...#W#...",
        "...###...",
        ".........",
        ".........",
        ".........",
    ],
];

const BOWTIE_ROWS: [&str; 9] = [
    ".........",
    "##.....##",
    "#W#...#W#",
    "#WW#.#Ww#",
    "#WWW#Www#",
    "#WW#.#wg#",
    "#w#...#g#",
    "##.....##",
    ".........",
];

/// The up arrow: a chevron, and its second frame a pixel higher and
/// hollow, so it reads as nudging upward.
const ARROWS: [[&str; 5]; 2] =
    [["...#...", "..#W#..", ".#WWW#.", "#WWWWW#", "#######"], ["..#W#..", ".#WWW#.", "#WW#WW#", "###.###", "......."]];

const MISSING_ROWS: [&str; 9] = [
    "MMMMKKKKK",
    "MMMMKKKKK",
    "MMMMKKKKK",
    "MMMMKKKKK",
    "KKKKMMMMM",
    "KKKKMMMMM",
    "KKKKMMMMM",
    "KKKKMMMMM",
    "KKKKMMMMM",
];

const WARNING_ROWS: [&str; 16] = [
    "................",
    ".......##.......",
    "......#YY#......",
    "......#YY#......",
    ".....#YYYY#.....",
    ".....#Y##Y#.....",
    "....#YY##YY#....",
    "....#YY##YY#....",
    "...#YYY##YYY#...",
    "...#YYY##YYY#...",
    "..#YYYYYYYYYY#..",
    "..#YYYY##YYYY#..",
    ".#YYYYY##YYYYY#.",
    ".#YYYYYYYYYYYY#.",
    ".##############.",
    "................",
];

const TICK_ROWS: [&str; 9] = [
    ".........",
    ".......WW",
    "......WWW",
    ".....WWW.",
    "WW..WWW..",
    "WWWWWW...",
    ".WWWW....",
    "..WW.....",
    ".........",
];

/// A layer's pixel.
pub fn pixel(layer: u16, x: usize, y: usize) -> [u8; 4] {
    match layer {
        l if (DEFAULT..DEFAULT + 4).contains(&l) => glyph(&DOTS[usize::from(l - DEFAULT)], x, y),
        BOWTIE => glyph(&BOWTIE_ROWS, x, y),
        l if (ARROW_UP..ARROW_UP + 2).contains(&l) => glyph(&ARROWS[usize::from(l - ARROW_UP)], x, y),
        l if (ARROW_DOWN..ARROW_DOWN + 2).contains(&l) => {
            if y < 5 {
                glyph(&ARROWS[usize::from(l - ARROW_DOWN)], x, 4 - y)
            } else {
                CLEAR
            }
        }
        BACKGROUND => {
            let (w, h) = BACKGROUND_SIZE;
            let edge = x == 0 || x == w - 1 || y == 0 || y == h - 1;
            let corner = (x == 0 || x == w - 1) && (y == 0 || y == h - 1);
            if x >= w || y >= h || corner {
                CLEAR
            } else if edge {
                // A black rim with the corners cut.
                [0, 0, 0, 255]
            } else if y == 1 {
                [58, 60, 70, 235]
            } else {
                [34, 36, 44, 235]
            }
        }
        MISSING => match MISSING_ROWS.get(y).and_then(|r| r.as_bytes().get(x)) {
            Some(b'M') => [248, 0, 248, 255],
            Some(b'K') => [0, 0, 0, 255],
            _ => CLEAR,
        },
        WARNING => match WARNING_ROWS[y].as_bytes()[x] {
            b'#' => [40, 32, 8, 255],
            b'Y' => [255, 206, 46, 255],
            _ => CLEAR,
        },
        TICK => glyph(&TICK_ROWS, x, y),
        _ => CLEAR,
    }
}

/// The built-in sprites' layers by id.
fn builtin(id: &str) -> Option<u16> {
    match id {
        "minecraft:default_0" => Some(DEFAULT),
        "minecraft:default_1" => Some(DEFAULT + 1),
        "minecraft:default_2" => Some(DEFAULT + 2),
        "minecraft:default_3" => Some(DEFAULT + 3),
        "minecraft:bowtie" => Some(BOWTIE),
        _ => None,
    }
}

/// Which layer draws each dot sprite id: the built-in five, and the
/// sprites the packs' styles add while layers last.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sprites {
    extra: BTreeMap<String, u16>,
}

impl Sprites {
    /// Gives each sprite `styles` name a layer. A name past the last
    /// reserved layer has none and draws as the missing texture.
    pub fn assign(styles: &Styles) -> Self {
        let mut extra = BTreeMap::new();
        let mut next = PACK;
        for id in styles.sprites() {
            if builtin(id).is_none() && next < TEX_END {
                extra.insert(id.to_string(), next);
                next += 1;
            }
        }
        Self { extra }
    }

    /// The layer of a sprite id; `None` (a style no pack has) and unknown
    /// ids are the missing texture.
    pub fn layer(&self, id: Option<&str>) -> u16 {
        id.and_then(|id| builtin(id).or_else(|| self.extra.get(id).copied())).unwrap_or(MISSING)
    }

    /// The pack-named sprites and their layers.
    pub fn extra(&self) -> impl Iterator<Item = (&str, u16)> {
        self.extra.iter().map(|(k, v)| (k.as_str(), *v))
    }
}

/// What the selected resource packs give the bar: styles and sprites.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Installed {
    pub styles: Styles,
    pub sprites: Sprites,
}

static INSTALLED: LazyLock<RwLock<Arc<Installed>>> = LazyLock::new(|| RwLock::new(Arc::new(Installed::default())));

/// Makes the packs' styles current (the resource reload).
pub fn install(styles: Styles) {
    let sprites = Sprites::assign(&styles);
    *INSTALLED.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(Installed { styles, sprites });
}

/// The current styles and sprite layers.
pub fn installed() -> Arc<Installed> {
    INSTALLED.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// `WaypointStyleManager`'s reload: the two built-in styles under every
/// `assets/<namespace>/waypoint_style/<path>.json` of the selected packs
/// (the top-most pack's copy of each). A file that doesn't parse is logged
/// and its style is missing, as Java's is.
pub fn load_styles(stack: &crate::resource_pack::Stack) -> Styles {
    let mut styles = Styles::default();
    for (namespace, path) in stack.list("waypoint_style", ".json") {
        let id = format!("{namespace}:{path}");
        let Some(bytes) = stack.get_bytes(&namespace, &format!("waypoint_style/{path}.json")) else { continue };
        let parsed = serde_json::from_slice::<serde_json::Value>(&bytes)
            .map_err(|e| e.to_string())
            .and_then(|v| super::Style::parse(&v));
        match parsed {
            Ok(style) => styles.insert(&id, style),
            Err(e) => {
                log::error!("Couldn't parse data file '{id}' from 'waypoint_style/{path}.json': {e}");
                styles.remove(&id);
            }
        }
    }
    styles
}

/// The packs' art for the bar's layers: each dot sprite's
/// `textures/gui/sprites/hud/locator_bar_dot/<path>.png`, and the arrows'
/// and the background's, fitted to the corner the bar draws.
#[cfg(feature = "client")]
pub fn load_textures(
    stack: &crate::resource_pack::Stack,
    styles: &Styles,
) -> Vec<crate::resource_pack::textures::Override> {
    use crate::resource_pack::stack::Found;
    use crate::resource_pack::textures::{Image, Override, Target, decode_png};
    let mut out = Vec::new();
    if !stack.has_packs() {
        return out;
    }
    // One pack image in a layer's corner at `w` × `h`.
    let corner = |image: &Image, w: usize, h: usize| {
        let fitted = image.resized(w, h);
        let px =
            (0..16 * 16).map(|i| if i % 16 < w && i / 16 < h { fitted.at(i % 16, i / 16) } else { CLEAR }).collect();
        Image { w: 16, h: 16, px }
    };
    let read = |namespace: &str, path: &str| -> Option<(String, Image)> {
        let Some(Found::Pack { id, bytes }) = stack.get(namespace, path) else { return None };
        match decode_png(&bytes) {
            Ok(image) => Some((id, image)),
            Err(e) => {
                log::warn!("Pack {id}: can't read {path}: {e}");
                None
            }
        }
    };
    let sprites = Sprites::assign(styles);
    let named = styles.sprites().into_iter().map(|id| (id, sprites.layer(Some(id)))).filter(|&(_, l)| l != MISSING);
    for (id, layer) in named {
        let (namespace, name) = id.split_once(':').unwrap_or(("minecraft", id));
        let path = format!("textures/gui/sprites/hud/locator_bar_dot/{name}.png");
        match read(namespace, &path) {
            Some((pack, image)) => {
                // An animated sprite shows its first frame.
                let meta = stack.get_bytes(namespace, &format!("{path}.mcmeta"));
                let image = image.first_frame(meta.as_deref());
                out.push(Override { target: Target::Layer(layer), pack, image: corner(&image, 9, 9), animation: None });
            }
            // A pack's sprite with no art is Java's missing texture.
            None if builtin(id).is_none() => out.push(Override {
                target: Target::Layer(layer),
                pack: String::new(),
                image: Image { w: 16, h: 16, px: (0..256).map(|i| pixel(MISSING, i % 16, i / 16)).collect() },
                animation: None,
            }),
            None => {}
        }
    }
    for (name, first) in [("locator_bar_arrow_up", ARROW_UP), ("locator_bar_arrow_down", ARROW_DOWN)] {
        let path = format!("textures/gui/sprites/hud/{name}.png");
        if let Some((pack, image)) = read("minecraft", &path) {
            // Java's sheet is two frames, one above the other.
            let frames = if image.h >= image.w && image.h >= 2 { 2 } else { 1 };
            let fh = image.h / frames;
            for f in 0..2 {
                let frame = image.crop(0, fh * f.min(frames - 1), image.w, fh);
                out.push(Override {
                    target: Target::Layer(first + f as u16),
                    pack: pack.clone(),
                    image: corner(&frame, 7, 5),
                    animation: None,
                });
            }
        }
    }
    if let Some((pack, image)) = read("minecraft", "textures/gui/sprites/hud/locator_bar_background.png") {
        let (w, h) = BACKGROUND_SIZE;
        out.push(Override { target: Target::Layer(BACKGROUND), pack, image: corner(&image, w, h), animation: None });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sprite_fits_its_corner() {
        let bounds = |layer: u16| {
            let mut max = (0, 0);
            for y in 0..16 {
                for x in 0..16 {
                    if pixel(layer, x, y)[3] != 0 {
                        max = (max.0.max(x + 1), max.1.max(y + 1));
                    }
                }
            }
            max
        };
        for l in DEFAULT..=BOWTIE {
            let (w, h) = bounds(l);
            assert!(w <= 9 && h <= 9 && w > 0, "dot layer {l} is {w} x {h}");
        }
        for l in ARROW_UP..ARROW_DOWN + 2 {
            let (w, h) = bounds(l);
            assert!(w <= 7 && h <= 5 && w > 0, "arrow layer {l} is {w} x {h}");
        }
        assert_eq!(bounds(BACKGROUND), BACKGROUND_SIZE);
        assert_eq!(bounds(MISSING), (9, 9));
        assert!(bounds(WARNING).0 <= 16 && bounds(TICK).0 <= 9);
        // The dots shrink with distance.
        let area = |l: u16| (0..256).filter(|i| pixel(l, i % 16, i / 16)[3] != 0).count();
        assert!(area(DEFAULT) > area(DEFAULT + 1) && area(DEFAULT + 1) > area(DEFAULT + 2));
        assert!(area(DEFAULT + 2) > area(DEFAULT + 3));
        // Down is up, mirrored.
        assert_eq!(pixel(ARROW_DOWN, 3, 4), pixel(ARROW_UP, 3, 0));
    }

    #[test]
    fn pack_sprites_take_the_layers_after_the_built_in_ones() {
        let mut styles = Styles::default();
        let own =
            super::super::Style::parse(&serde_json::json!({"sprites": ["minecraft:default_0", "pack:star", "ring"]}))
                .expect("a style");
        styles.insert("pack:star", own);
        let sprites = Sprites::assign(&styles);
        assert_eq!(sprites.layer(Some("minecraft:default_2")), DEFAULT + 2);
        assert_eq!(sprites.layer(Some("minecraft:bowtie")), BOWTIE);
        assert_eq!(sprites.layer(Some("pack:star")), PACK);
        assert_eq!(sprites.layer(Some("minecraft:ring")), PACK + 1);
        assert_eq!(sprites.layer(Some("pack:none")), MISSING);
        assert_eq!(sprites.layer(None), MISSING);
        // More sprites than layers: the rest are missing, nothing leaves the range.
        let many: Vec<String> = (0..40).map(|i| format!("pack:s{i:02}")).collect();
        styles.insert("pack:many", super::super::Style { near: 1, far: 2, sprites: many });
        let sprites = Sprites::assign(&styles);
        assert!(sprites.extra().all(|(_, l)| (PACK..TEX_END).contains(&l)));
        assert_eq!(sprites.extra().count(), usize::from(TEX_END - PACK));
    }
}
