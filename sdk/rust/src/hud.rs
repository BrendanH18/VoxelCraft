//! What the mod draws over the game: bars, texts, items and pictures. Client
//! code only.
//!
//! A [`List`] of things to draw hangs from a corner, an edge or the middle of
//! the player's view. The game draws it each frame until the mod sets another
//! one with the same id or removes it, so set it when something changed.
//! Setting the same again costs next to nothing.
//!
//! ```
//! use voxelcraft_mod::event::Tick;
//! use voxelcraft_mod::hud::{self, Anchor, Bar, Icon, Label, List, Rect};
//! use voxelcraft_mod::text::{Color, Text};
//! use voxelcraft_mod::{Handlers, Item, Result, client};
//!
//! fn start(on: &mut Handlers) -> Result {
//!     on.event(|_, _: Tick| -> Result {
//!         let me = client::player(0)?;
//!         let list = List::new(Anchor::BottomLeft)
//!             .offset(4, 4)
//!             .draw(Rect::new(90, 22).color(Color::BLACK.opacity(0.5)).border(Color::WHITE))
//!             .draw(Icon::new(Item::new("minecraft:apple")).at(3, 3))
//!             .draw(Label::new(Text::new("Health").bold()).at(23, 3).color(Color::RED))
//!             .draw(Bar::new(60, me.health / me.max_health).at(23, 13).color(Color::RED));
//!         hud::set("health", list)
//!     });
//!     Ok(())
//! }
//! # let mut game = voxelcraft_mod::testing::Game::client(start);
//! # game.ticks(1);
//! # assert_eq!(game.trouble(), [""; 0]);
//! # assert_eq!(game.take_calls().last().unwrap()["elements"][3]["value"], 1.0);
//! ```
//!
//! Distances are in the pixels of Java's GUI, which grow with the GUI Scale
//! option. A thing's place is its top left corner, from the list's own. Later
//! ones are drawn over earlier ones.

use serde::Serialize;
use serde_json::{Value, json};

use crate::client::Seat;
use crate::text::{Color, Text};
use crate::{Item, Result, call_as};

/// Where in the view a list hangs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Anchor {
    /// The top left corner.
    #[default]
    TopLeft,
    /// The middle of the top edge.
    Top,
    /// The top right corner.
    TopRight,
    /// The middle of the left edge.
    Left,
    /// The middle of the view.
    Center,
    /// The middle of the right edge.
    Right,
    /// The bottom left corner.
    BottomLeft,
    /// The middle of the bottom edge.
    Bottom,
    /// The bottom right corner.
    BottomRight,
}

/// Things to draw, for [`set`].
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct List {
    anchor: Anchor,
    x: f64,
    y: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    height: Option<f64>,
    elements: Vec<Element>,
}

impl List {
    /// An empty list, which hangs here.
    pub fn new(anchor: Anchor) -> List {
        List { anchor, ..List::default() }
    }

    /// How far it is from the edge, inward: from the right edge to the left
    /// and from the bottom up. From the middle it is right and down.
    #[must_use]
    pub fn offset(mut self, x: impl Into<f64>, y: impl Into<f64>) -> List {
        (self.x, self.y) = (x.into(), y.into());
        self
    }

    /// How large it counts as when it is placed. Without this it is as large
    /// as what is in it, so it moves when a text in it gets longer, unless it
    /// hangs from the left. Nothing is cut off.
    #[must_use]
    pub fn size(mut self, width: impl Into<f64>, height: impl Into<f64>) -> List {
        (self.width, self.height) = (Some(width.into()), Some(height.into()));
        self
    }

    /// Adds something to draw, over what is there: a [`Rect`], [`Label`],
    /// [`Icon`], [`Image`] or [`Bar`].
    #[must_use]
    pub fn draw(mut self, element: impl Into<Element>) -> List {
        self.elements.push(element.into());
        self
    }
}

impl<E: Into<Element>> Extend<E> for List {
    fn extend<I: IntoIterator<Item = E>>(&mut self, elements: I) {
        self.elements.extend(elements.into_iter().map(Into::into));
    }
}

/// One thing to draw.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Element {
    /// A rectangle.
    Rect(Rect),
    /// A text.
    #[serde(rename = "text")]
    Label(Label),
    /// An item.
    #[serde(rename = "item")]
    Icon(Icon),
    /// A picture.
    Image(Image),
    /// A bar that is full part of the way.
    Bar(Bar),
}

macro_rules! elements {
    ($($element:ident)*) => {$(
        impl From<$element> for Element {
            fn from(element: $element) -> Element {
                Element::$element(element)
            }
        }

        impl $element {
            /// Puts it at this place of its list. Without this it is at 0, 0.
            #[must_use]
            pub fn at(mut self, x: impl Into<f64>, y: impl Into<f64>) -> $element {
                (self.x, self.y) = (x.into(), y.into());
                self
            }
        }
    )*};
}

elements!(Rect Label Icon Image Bar);

/// A rectangle. It needs a colour, a border or both.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Rect {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    border: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    border_width: Option<f64>,
}

impl Rect {
    /// This large.
    pub fn new(width: impl Into<f64>, height: impl Into<f64>) -> Rect {
        let (width, height) = (width.into(), height.into());
        Rect { x: 0.0, y: 0.0, width, height, color: None, border: None, border_width: None }
    }

    /// The colour inside.
    #[must_use]
    pub fn color(mut self, color: Color) -> Rect {
        self.color = Some(color);
        self
    }

    /// Draws a line inside its edges.
    #[must_use]
    pub fn border(mut self, color: Color) -> Rect {
        self.border = Some(color);
        self
    }

    /// How thick that line is. Without this 1.
    #[must_use]
    pub fn border_width(mut self, width: impl Into<f64>) -> Rect {
        self.border_width = Some(width.into());
        self
    }
}

/// Which part of a text is at its place.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Align {
    /// The left end of each line.
    #[default]
    Left,
    /// The middle of each line.
    Center,
    /// The right end of each line.
    Right,
}

/// A text. A line is 9 high.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Label {
    x: f64,
    y: f64,
    text: Text,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<Color>,
    shadow: bool,
    align: Align,
    #[serde(skip_serializing_if = "Option::is_none")]
    scale: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    wrap: Option<u32>,
}

impl Label {
    /// These words, in white where they have no colour of their own.
    pub fn new(text: impl Into<Text>) -> Label {
        let text = text.into();
        Label { x: 0.0, y: 0.0, text, color: None, shadow: true, align: Align::Left, scale: None, wrap: None }
    }

    /// The colour of what has none of its own. Its opacity is the whole
    /// text's.
    #[must_use]
    pub fn color(mut self, color: Color) -> Label {
        self.color = Some(color);
        self
    }

    /// Whether it has a shadow. Without this it has.
    #[must_use]
    pub fn shadow(mut self, shadow: bool) -> Label {
        self.shadow = shadow;
        self
    }

    /// Which part of it is at its place. Without this the left end.
    #[must_use]
    pub fn align(mut self, align: Align) -> Label {
        self.align = align;
        self
    }

    /// How many times as large, 0.25 to 16.
    #[must_use]
    pub fn scale(mut self, scale: impl Into<f64>) -> Label {
        self.scale = Some(scale.into());
        self
    }

    /// Breaks lines that are wider than this, before
    /// [`scale`](Label::scale).
    #[must_use]
    pub fn wrap(mut self, width: u32) -> Label {
        self.wrap = Some(width);
        self
    }
}

impl<T: Into<Text>> From<T> for Label {
    fn from(text: T) -> Label {
        Label::new(text)
    }
}

impl From<&Label> for Label {
    fn from(label: &Label) -> Label {
        label.clone()
    }
}

/// An item as in a slot, 16 by 16.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Icon {
    x: f64,
    y: f64,
    item: Item,
    #[serde(skip_serializing_if = "Option::is_none")]
    scale: Option<f64>,
    decorations: bool,
}

impl Icon {
    /// This item.
    pub fn new(item: Item) -> Icon {
        Icon { x: 0.0, y: 0.0, item, scale: None, decorations: true }
    }

    /// How many times as large, 0.25 to 16.
    #[must_use]
    pub fn scale(mut self, scale: impl Into<f64>) -> Icon {
        self.scale = Some(scale.into());
        self
    }

    /// Whether it has its count and how worn it is. Without this it has.
    #[must_use]
    pub fn decorations(mut self, show: bool) -> Icon {
        self.decorations = show;
        self
    }
}

/// A picture, or a part of one.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Image {
    x: f64,
    y: f64,
    texture: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    height: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    part: Option<[f64; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<Color>,
}

impl Image {
    /// A texture by its id: `my_mod:gui/orb` for
    /// `assets/my_mod/textures/gui/orb.png` in the mod's folder. Of the
    /// game's own there are those of blocks and items, such as
    /// `minecraft:item/apple`.
    pub fn new(texture: impl Into<String>) -> Image {
        Image { x: 0.0, y: 0.0, texture: texture.into(), width: None, height: None, part: None, color: None }
    }

    /// How large it is drawn. Without this 16 by 16.
    #[must_use]
    pub fn size(mut self, width: impl Into<f64>, height: impl Into<f64>) -> Image {
        (self.width, self.height) = (Some(width.into()), Some(height.into()));
        self
    }

    /// Draws only this part of the picture: its left and top edge, its width
    /// and its height, in the picture's own pixels.
    #[must_use]
    pub fn part(mut self, x: u32, y: u32, width: u32, height: u32) -> Image {
        self.part = Some([x, y, width, height].map(f64::from));
        self
    }

    /// Multiplies the picture with a colour. One with an opacity makes it
    /// see-through.
    #[must_use]
    pub fn color(mut self, color: Color) -> Image {
        self.color = Some(color);
        self
    }
}

/// Which way a bar fills.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Toward {
    /// From the left to the right.
    #[default]
    Right,
    /// From the right to the left.
    Left,
    /// From the bottom to the top.
    Up,
    /// From the top to the bottom.
    Down,
}

/// A bar that is full part of the way.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Bar {
    x: f64,
    y: f64,
    width: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    height: Option<f64>,
    value: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    color: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    background: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    border: Option<Color>,
    #[serde(skip_serializing_if = "Option::is_none")]
    border_width: Option<f64>,
    toward: Toward,
}

impl Bar {
    /// A bar this wide, white on black. `value` is how full it is, 0 to 1.
    /// What is outside counts as empty or full, and no number (`0.0 / 0.0`)
    /// as empty.
    pub fn new(width: impl Into<f64>, value: impl Into<f64>) -> Bar {
        let value = value.into();
        let value = if value.is_nan() { 0.0 } else { value.clamp(0.0, 1.0) };
        Bar {
            x: 0.0,
            y: 0.0,
            width: width.into(),
            height: None,
            value,
            color: None,
            background: None,
            border: None,
            border_width: None,
            toward: Toward::Right,
        }
    }

    /// How high it is. Without this 5.
    #[must_use]
    pub fn height(mut self, height: impl Into<f64>) -> Bar {
        self.height = Some(height.into());
        self
    }

    /// The colour of the full part.
    #[must_use]
    pub fn color(mut self, color: Color) -> Bar {
        self.color = Some(color);
        self
    }

    /// The colour of the empty part.
    #[must_use]
    pub fn background(mut self, color: Color) -> Bar {
        self.background = Some(color);
        self
    }

    /// Draws a line around it, inside its edges.
    #[must_use]
    pub fn border(mut self, color: Color) -> Bar {
        self.border = Some(color);
        self
    }

    /// How thick that line is. Without this 1.
    #[must_use]
    pub fn border_width(mut self, width: impl Into<f64>) -> Bar {
        self.border_width = Some(width.into());
        self
    }

    /// Which way it fills. Without this to the right.
    #[must_use]
    pub fn toward(mut self, toward: Toward) -> Bar {
        self.toward = toward;
        self
    }
}

fn listed(id: &str, list: List) -> Value {
    let mut args = json!(list);
    args["id"] = id.into();
    args
}

/// Draws a list in place of the one with this id, for everyone at this
/// window: with split screen there are more players than one.
pub fn set(id: &str, list: List) -> Result {
    call_as("hud.set", listed(id, list))
}

/// Draws a list for one player at this window, in place of the one with this
/// id that everyone has. An empty list hides that one.
pub fn set_for(seat: impl Into<Seat>, id: &str, list: List) -> Result {
    call_as("hud.set", seat.into().and(listed(id, list)))
}

/// Removes the lists with this id, everyone's and each player's own. True if
/// there was one.
pub fn remove(id: &str) -> Result<bool> {
    call_as("hud.remove", json!({"id": id}))
}

/// Removes a player's own list with this id. The one for everyone is what
/// they see then. True if there was one.
pub fn remove_for(seat: impl Into<Seat>, id: &str) -> Result<bool> {
    call_as("hud.remove", seat.into().and(json!({"id": id})))
}

/// Removes everything the mod draws. True if there was something.
pub fn clear() -> Result<bool> {
    call_as("hud.clear", Value::Null)
}

/// Removes a player's own lists. True if there was one.
pub fn clear_for(seat: impl Into<Seat>) -> Result<bool> {
    call_as("hud.clear", seat.into().and(json!({})))
}
