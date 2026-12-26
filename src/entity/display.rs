//! The five map-making entity types. The server's position is always the
//! command target, even while a display is moving on screen. Only an
//! interaction has a hit box. None ticks physics or trips block triggers.
//! Java 26.4.1: Display, Interaction, Marker and EntityTypes.

mod codec;
pub(crate) use codec::uuid;
mod transform;
pub use transform::Transformation;

use glam::DVec3;

use super::Entities;
use super::holder::Uuid;
use super::tags::Tags;
use super::targets::{Key, Placement, boxed};
use crate::inventory::Stack;
use crate::nbt::Compound;
use crate::resource_pack::models::DisplayContext;
use crate::text::Text;
use crate::world::block::Block;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Block,
    Item,
    Text,
    Interaction,
    Marker,
}

impl Kind {
    pub const ALL: [Self; 5] = [Self::Block, Self::Item, Self::Text, Self::Interaction, Self::Marker];

    pub fn id(self) -> &'static str {
        match self {
            Self::Block => "block_display",
            Self::Item => "item_display",
            Self::Text => "text_display",
            Self::Interaction => "interaction",
            Self::Marker => "marker",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        let path = id.strip_prefix("minecraft:").unwrap_or(id);
        Self::ALL.into_iter().find(|kind| kind.id() == path)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action {
    pub player: Uuid,
    pub timestamp: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interaction {
    pub width: f32,
    pub height: f32,
    pub response: bool,
    pub attack: Option<Action>,
    pub interaction: Option<Action>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Billboard {
    Fixed,
    Vertical,
    Horizontal,
    Center,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alignment {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug)]
pub struct Lettering {
    pub text: Text,
    pub line_width: i32,
    pub alignment: Alignment,
    pub shadow: bool,
    pub see_through: bool,
    pub default_background: bool,
    #[cfg(feature = "client")]
    lines: std::sync::OnceLock<Vec<(Text, i32)>>,
}

#[cfg(feature = "client")]
impl Lettering {
    /// Rewrap only when the server replaces this text. Limit the portion
    /// that generates geometry, leaving the complete component in commands
    /// and saves. Very narrow lines can otherwise expand to one per glyph.
    pub(super) fn lines(&self) -> &[(Text, i32)] {
        self.lines.get_or_init(|| {
            let text = self.text.with_keys(crate::text::key_name);
            let prefix = text.as_str().char_indices().nth(2048).map(|(end, _)| text.slice(0, end));
            crate::text::wrap(prefix.as_ref().unwrap_or(&text), self.line_width)
                .into_iter()
                .map(|line| {
                    let width = crate::text::width(&line);
                    (line, width)
                })
                .collect()
        })
    }
}

#[derive(Clone, Debug)]
pub enum Picture {
    Block(Block),
    Item(Option<Stack>, DisplayContext),
    Text(Lettering),
}

/// The fields that interpolate together. Opacity is a signed byte in
/// Display.TextDisplay, converted to unsigned *after* interpolating.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Appearance {
    pub transformation: Transformation,
    pub shadow_radius: f32,
    pub shadow_strength: f32,
    pub background: i32,
    pub text_opacity: i8,
}

impl Appearance {
    fn lerp(self, end: Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        let color = self.background.to_be_bytes();
        let to = end.background.to_be_bytes();
        Self {
            transformation: self.transformation.interpolate(end.transformation, t),
            shadow_radius: mix(self.shadow_radius, end.shadow_radius),
            shadow_strength: mix(self.shadow_strength, end.shadow_strength),
            background: i32::from_be_bytes(std::array::from_fn(|i| mix(color[i] as f32, to[i] as f32).floor() as u8)),
            text_opacity: mix(self.text_opacity as f32, end.text_opacity as f32).floor() as i8,
        }
    }
}

/// A transition starts at the last visible value, even when it interrupts
/// another. The delay can be negative. It is never part of a world save.
#[derive(Clone, Copy, Debug)]
struct Transition<T> {
    from: T,
    elapsed: i64,
}

impl<T> Transition<T> {
    fn progress(&self, ticks: i32, partial: f64) -> f64 {
        ((self.elapsed as f64 + partial) / f64::from(ticks)).clamp(0.0, 1.0)
    }
}

#[derive(Clone, Copy, Debug)]
struct Location {
    pos: DVec3,
    rotation: [f64; 2],
}

#[derive(Clone, Debug)]
pub struct Display {
    pub picture: Picture,
    pub appearance: Appearance,
    pub billboard: Billboard,
    /// Overrides for sky and block light, in that order, 0..15.
    pub brightness: Option<[u8; 2]>,
    pub view_range: f32,
    /// The culling box, independent of both the picture and the hit box.
    pub width: f32,
    pub height: f32,
    pub glow_color_override: i32,
    pub interpolation_duration: i32,
    pub teleport_duration: i32,
    changing: Option<Transition<Appearance>>,
    moving: Option<Transition<Location>>,
}

impl Display {
    pub fn at(&self, partial: f64) -> Appearance {
        let Some(change) = self.changing else { return self.appearance };
        let t = change.progress(self.interpolation_duration, partial) as f32;
        change.from.lerp(self.appearance, t)
    }

    fn tick(&mut self) {
        fn advance<T>(state: &mut Option<Transition<T>>, duration: i32) {
            if let Some(change) = state {
                change.elapsed += 1;
                if change.elapsed >= i64::from(duration) {
                    *state = None;
                }
            }
        }
        advance(&mut self.changing, self.interpolation_duration);
        advance(&mut self.moving, self.teleport_duration);
    }
}

#[derive(Clone, Debug)]
pub enum Body {
    Display(Box<Display>),
    Interaction(Interaction),
    Marker,
}

#[derive(Clone, Debug)]
pub struct DisplayEntity {
    pub pos: DVec3,
    /// Saved Entity fields. These are queryable even though this family
    /// does not apply motion or resolve collisions each tick.
    pub(super) motion: DVec3,
    pub(super) on_ground: bool,
    /// Yaw and pitch in Java degrees.
    pub rotation: [f64; 2],
    pub uuid: Uuid,
    pub tags: Tags,
    pub body: Body,
    pub name: Option<Text>,
    pub glowing: bool,
    /// Other saved properties, including the map's arbitrary `data` compound.
    /// Never sent to guests.
    properties: Compound,
}

impl DisplayEntity {
    pub(super) fn name_visible(&self) -> bool {
        self.properties.boolean("CustomNameVisible") == Some(true)
    }

    pub fn kind(&self) -> Kind {
        match &self.body {
            Body::Marker => Kind::Marker,
            Body::Interaction(_) => Kind::Interaction,
            Body::Display(d) => match d.picture {
                Picture::Block(_) => Kind::Block,
                Picture::Item(..) => Kind::Item,
                Picture::Text(_) => Kind::Text,
            },
        }
    }

    pub fn display(&self) -> Option<&Display> {
        if let Body::Display(d) = &self.body { Some(d) } else { None }
    }

    pub fn interaction(&self) -> Option<&Interaction> {
        if let Body::Interaction(i) = &self.body { Some(i) } else { None }
    }

    /// PiercingWeapon explicitly accepts an Interaction after checking
    /// invulnerability. Ordinary projectiles pass through every map entity.
    pub(crate) fn spear_target(&self) -> bool {
        self.interaction().is_some()
            && self.properties.boolean("Invulnerable") != Some(true)
            && self.properties.int("invulnerable_time").unwrap_or(0) <= 0
    }

    /// Java's ItemDisplay.getSlot exposes exactly slot 0, including when empty.
    pub fn slot(&self) -> Option<Option<Stack>> {
        if let Picture::Item(stack, _) = self.display()?.picture { Some(stack) } else { None }
    }

    pub fn set_slot(&mut self, stack: Option<Stack>) -> bool {
        let Body::Display(d) = &mut self.body else { return false };
        let Picture::Item(item, _) = &mut d.picture else { return false };
        *item = stack;
        true
    }

    pub fn placement(&self) -> Placement {
        let (width, height) = self.interaction().map_or((0., 0.), |i| (f64::from(i.width), f64::from(i.height)));
        let (a, b) = boxed(self.pos, width, height);
        Placement { pos: self.pos, rotation: self.rotation, aabb: (a.min(b), a.max(b)), eye_height: height * 0.85 }
    }

    /// Interpolate the shortest turn through the -180/180 boundary.
    pub fn location(&self, partial: f64) -> (DVec3, [f64; 2]) {
        if let Some(d) = self.display()
            && let Some(m) = d.moving
        {
            let t = m.progress(d.teleport_duration, partial);
            let turn = |a: f64, b: f64| a + ((b - a + 180.0).rem_euclid(360.0) - 180.0) * t;
            let angles = std::array::from_fn(|i| turn(m.from.rotation[i], self.rotation[i]));
            return (m.from.pos.lerp(self.pos, t), angles);
        }
        (self.pos, self.rotation)
    }

    pub fn move_to(&mut self, pos: DVec3, rotation: Option<[f64; 2]>) {
        let rotation = rotation.unwrap_or(self.rotation);
        if (self.pos, self.rotation) == (pos, rotation) {
            return;
        }
        let (old, angles) = self.location(0.0);
        if let Body::Display(d) = &mut self.body {
            d.moving = (d.teleport_duration > 0)
                .then_some(Transition { from: Location { pos: old, rotation: angles }, elapsed: 0 });
        }
        (self.pos, self.rotation) = (pos, rotation);
    }

    pub(crate) fn record(&mut self, action: Action, attack: bool) -> bool {
        let Body::Interaction(i) = &mut self.body else { return false };
        if attack {
            i.attack = Some(action);
        } else {
            i.interaction = Some(action);
        }
        i.response
    }
}

impl Entities {
    pub fn spawn_display(&mut self, kind: Kind, pos: DVec3) -> Key {
        let key = Key::Display(self.displays.len());
        self.displays.push(DisplayEntity::new(kind, pos));
        self.give_uuid(key);
        key
    }

    pub(super) fn tick_displays(&mut self) {
        for entity in &mut self.displays {
            if let Body::Display(d) = &mut entity.body {
                d.tick();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nbt::{self, Tag};
    use glam::Vec3;

    fn tag(s: &str) -> Compound {
        let Tag::Compound(c) = nbt::parse(s).unwrap() else { panic!() };
        c
    }

    #[test]
    fn interrupted_animation_resumes_from_the_visible_value_and_delay_is_transient() {
        let mut e = Entities::new(2);
        e.spawn_display(Kind::Text, DVec3::ZERO);
        let v = &mut e.displays[0];
        let initial =
            tag(r#"{text:"Phase",interpolation_duration:4,teleport_duration:4,background:0,text_opacity:0b}"#);
        v.apply(&initial, None, true);
        let start = tag(
            r#"{text:"Phase",start_interpolation:2,interpolation_duration:4,teleport_duration:4,background:-1,text_opacity:100b,shadow_radius:2f,shadow_strength:0.5f}"#,
        );
        v.apply(&start, None, false);
        v.move_to(DVec3::X * 4., Some([90., 0.]));
        assert!(!v.tag(false).contains("start_interpolation"));
        for _ in 0..2 {
            e.tick_displays();
        }
        let at = |e: &Entities| e.displays[0].display().unwrap().at(0.);
        assert_eq!((at(&e).text_opacity, at(&e).shadow_radius), (0, 0.));
        assert_eq!(e.displays[0].location(0.), (DVec3::X * 2., [45., 0.]));
        e.displays[0].move_to(DVec3::Z * 4., Some([0., 0.]));
        for _ in 0..2 {
            e.tick_displays();
        }
        assert_eq!(e.displays[0].location(0.), (DVec3::new(1., 0., 2.), [22.5, 0.]));
        let half = at(&e);
        assert_eq!(
            (half.background.to_be_bytes(), half.text_opacity, half.shadow_radius, half.shadow_strength),
            ([127; 4], 50, 1., 0.75)
        );
        e.displays[0].apply(&initial, None, false);
        assert_eq!(at(&e), half);
        e.tick_displays();
        assert_eq!((at(&e).shadow_radius, at(&e).text_opacity), (0.75, 37));
        let mut guest = Entities::new(3);
        guest.apply_replica_extras(&e.replica_extras(DVec3::ZERO, 10.));
        assert_eq!(at(&guest), at(&e));
        for _ in 0..3 {
            e.tick_displays();
            guest.tick_displays();
        }
        assert_eq!(at(&guest), at(&e));
        assert_eq!(at(&e).text_opacity, 0);
        assert_eq!(e.displays[0].location(0.), (DVec3::Z * 4., [0.; 2]));
    }

    #[test]
    fn a_bad_save_row_does_not_discard_the_other_entities_and_old_saves_start_empty() {
        let mut e = Entities::new(1);
        e.spawn_display(Kind::Marker, DVec3::X);
        e.spawn_display(Kind::Text, DVec3::Y);
        let mut props = std::collections::BTreeMap::new();
        e.save_displays(&mut props);
        let original = props.clone();
        let values: serde_json::Value = serde_json::from_str(&props["displays"]).unwrap();
        props.insert("displays".into(), serde_json::json!([values[0], "bad", 0, values[1]]).to_string());
        e.load_displays(&props);
        assert_eq!(e.displays.len(), 2);
        e.save_displays(&mut props);
        assert_eq!(props, original);
        e.load_displays(&Default::default());
        assert!(e.displays.is_empty());
        e.save_displays(&mut props);
        assert!(props.is_empty());
    }

    #[test]
    fn malformed_values_have_finite_defaults_and_guests_are_bounded() {
        let mut e = Entities::new(1);
        e.spawn_display(Kind::Item, DVec3::ZERO);
        let s = &mut e.displays[0];
        let input = tag(
            r#"{item:{id:"minecraft:diamond",count:100},billboard:elsewhere,brightness:{sky:16,block:13},teleport_duration:-2,transformation:{translation:[0,0,0],left_rotation:[0,0,0,0],scale:[1,1,1],right_rotation:[0,0,0,1]}}"#,
        );
        s.apply(&input, None, true);
        let d = s.display().unwrap();
        assert_eq!(s.slot(), Some(None));
        assert_eq!((d.brightness, d.teleport_duration, d.billboard), (None, 0, Billboard::Fixed));
        assert_eq!(d.appearance.transformation.scale, Vec3::ONE);
        assert_eq!(d.appearance.transformation.matrix(), glam::Mat4::IDENTITY);
        for _ in 0..149 {
            e.spawn_display(Kind::Interaction, DVec3::ZERO);
        }
        let wire = e.replica_extras(DVec3::ZERO, 10.);
        assert_eq!(wire["displays"].as_array().unwrap().len(), 128);
        let mut guest = Entities::new(2);
        guest.apply_replica_extras(&wire);
        assert_eq!(guest.displays.len(), 128);
        guest.apply_replica_extras(&serde_json::json!({}));
        assert!(guest.displays.is_empty());
    }
}
