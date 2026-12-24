//! A single mapping for /summon, /data, selectors and saved entities.
//! The LAN form leaves server-only information out and carries any
//! ongoing movement so a snapshot doesn't restart a transition.

use std::collections::{BTreeMap, BinaryHeap};

use super::*;
use crate::commands::entity_nbt::{stack_from_tag, stack_tag};
use crate::nbt::{self, Tag};
use crate::text;
use serde_json::Value;

fn float(data: &Compound, key: &str, default: f32) -> f32 {
    data.number(key).map(|v| v as f32).filter(|v| v.is_finite()).unwrap_or(default)
}

fn rotation(data: &Compound) -> [f64; 2] {
    let [yaw, pitch] = data.vec2("Rotation").unwrap_or_default().map(|v| if v.is_finite() { f64::from(v) } else { 0. });
    [yaw, pitch.clamp(-90., 90.)]
}

fn position(data: &Compound) -> Option<DVec3> {
    let [x, y, z] = data.vec3("Pos")?;
    let pos = DVec3::new(x, y, z);
    (pos.is_finite() && x.abs().max(z.abs()) <= 3e7 && y.abs() <= 2e7).then_some(pos)
}

fn place(out: &mut Compound, pos: DVec3, rotation: [f64; 2]) {
    out.put("Pos", Tag::doubles(pos.to_array()));
    out.put("Rotation", Tag::floats(&rotation.map(|a| a as f32)));
}

/// The generic styled text writer wraps runs in an empty root. A single
/// styled run is already a complete component. Keep it at the root so
/// editing text.text or text.color edits that run, without a stale suffix.
fn component(text: &Text) -> Tag {
    let mut tag = text::to_tag(text);
    if let Tag::Compound(root) = &mut tag
        && let Some(Tag::List(extra)) = root.get_mut("extra")
        && extra.len() == 1
    {
        return extra.pop().unwrap();
    }
    tag
}

pub(crate) fn uuid(tag: &Tag) -> Option<Uuid> {
    let Tag::IntArray(ints) = tag else { return None };
    if ints.len() != 4 {
        return None;
    }
    Some(Uuid(ints.iter().fold(0, |n, &i| (n << 32) | u128::from(i as u32))))
}

impl Action {
    fn read(data: &Compound) -> Option<Self> {
        Some(Self { player: uuid(data.get("player")?)?, timestamp: data.get("timestamp")?.as_i64()? })
    }

    fn tag(&self) -> Tag {
        let mut out = Compound::new();
        out.put("player", Tag::IntArray(self.player.ints().to_vec()));
        out.put("timestamp", Tag::Long(self.timestamp));
        Tag::Compound(out)
    }
}

impl Appearance {
    fn read(data: &Compound) -> Self {
        Self {
            transformation: data.get("transformation").and_then(Transformation::read).unwrap_or_default(),
            shadow_radius: float(data, "shadow_radius", 0.),
            shadow_strength: float(data, "shadow_strength", 1.),
            background: data.int("background").unwrap_or(0x4000_0000),
            text_opacity: data.get("text_opacity").and_then(Tag::as_i8).unwrap_or(-1),
        }
    }

    fn write(self, out: &mut Compound, text: bool) {
        out.put("transformation", self.transformation.tag());
        out.put("shadow_radius", Tag::Float(self.shadow_radius));
        out.put("shadow_strength", Tag::Float(self.shadow_strength));
        if text {
            out.put("background", Tag::Int(self.background));
            out.put("text_opacity", Tag::Byte(self.text_opacity));
        }
    }
}

impl Body {
    fn read(kind: Kind, data: &Compound, resolved: Option<Text>) -> Self {
        let picture = match kind {
            Kind::Marker => return Self::Marker,
            Kind::Interaction => {
                return Self::Interaction(Interaction {
                    width: float(data, "width", 1.),
                    height: float(data, "height", 1.),
                    response: data.boolean("response").unwrap_or(false),
                    attack: data.compound("attack").and_then(Action::read),
                    interaction: data.compound("interaction").and_then(Action::read),
                });
            }
            Kind::Block => {
                let block = data.get("block_state").and_then(crate::commands::state_from_tag).unwrap_or(Block::AIR);
                Picture::Block(block)
            }
            Kind::Item => {
                let stack = data.compound("item").and_then(stack_from_tag).filter(|s| s.count <= 99);
                let view = DisplayContext::ALL
                    .into_iter()
                    .find(|context| data.string("item_display") == Some(context.name()))
                    .unwrap_or(DisplayContext::None);
                Picture::Item(stack, view)
            }
            Kind::Text => Picture::Text(Lettering {
                text: resolved.or_else(|| data.get("text").and_then(text::from_tag)).unwrap_or_default(),
                line_width: data.int("line_width").unwrap_or(200),
                alignment: match data.string("alignment") {
                    Some("left") => Alignment::Left,
                    Some("right") => Alignment::Right,
                    _ => Alignment::Center,
                },
                shadow: data.boolean("shadow").unwrap_or(false),
                see_through: data.boolean("see_through").unwrap_or(false),
                default_background: data.boolean("default_background").unwrap_or(false),
                #[cfg(feature = "client")]
                lines: Default::default(),
            }),
        };
        let brightness = data.compound("brightness").and_then(|c| {
            let read = |key| u8::try_from(c.int(key)?).ok().filter(|&v| v <= 15);
            Some([read("sky")?, read("block")?])
        });
        Self::Display(Box::new(Display {
            picture,
            appearance: Appearance::read(data),
            billboard: match data.string("billboard") {
                Some("vertical") => Billboard::Vertical,
                Some("horizontal") => Billboard::Horizontal,
                Some("center") => Billboard::Center,
                _ => Billboard::Fixed,
            },
            brightness,
            view_range: float(data, "view_range", 1.),
            width: float(data, "width", 0.),
            height: float(data, "height", 0.),
            glow_color_override: data.int("glow_color_override").unwrap_or(-1),
            interpolation_duration: data.int("interpolation_duration").unwrap_or(0),
            teleport_duration: data.int("teleport_duration").unwrap_or(0).clamp(0, 59),
            changing: None,
            moving: None,
        }))
    }

    fn write(&self, out: &mut Compound, guest: bool) {
        match self {
            Self::Marker => {}
            Self::Interaction(i) => {
                out.put("width", Tag::Float(i.width));
                out.put("height", Tag::Float(i.height));
                out.put("response", Tag::bool(i.response));
                if !guest {
                    if let Some(a) = i.attack {
                        out.put("attack", a.tag());
                    }
                    if let Some(a) = i.interaction {
                        out.put("interaction", a.tag());
                    }
                }
            }
            Self::Display(d) => d.write(out, guest),
        }
    }
}

impl Display {
    fn write(&self, out: &mut Compound, guest: bool) {
        self.appearance.write(out, matches!(self.picture, Picture::Text(_)));
        let billboard = match self.billboard {
            Billboard::Fixed => "fixed",
            Billboard::Horizontal => "horizontal",
            Billboard::Vertical => "vertical",
            Billboard::Center => "center",
        };
        out.put("billboard", Tag::string(billboard));
        out.put("interpolation_duration", Tag::Int(self.interpolation_duration));
        out.put("teleport_duration", Tag::Int(self.teleport_duration));
        out.put("view_range", Tag::Float(self.view_range));
        out.put("width", Tag::Float(self.width));
        out.put("height", Tag::Float(self.height));
        out.put("glow_color_override", Tag::Int(self.glow_color_override));
        if let Some([sky, block]) = self.brightness {
            let mut light = Compound::new();
            light.put("sky", Tag::Int(sky.into()));
            light.put("block", Tag::Int(block.into()));
            out.put("brightness", Tag::Compound(light));
        }
        match &self.picture {
            Picture::Block(block) => {
                out.put("block_state", crate::commands::state_tag(*block));
            }
            Picture::Item(stack, context) => {
                if let Some(stack) = stack {
                    out.put("item", Tag::Compound(stack_tag(stack)));
                }
                out.put("item_display", Tag::string(context.name()));
            }
            Picture::Text(t) => {
                out.put("text", component(&t.text));
                out.put("line_width", Tag::Int(t.line_width));
                out.put("shadow", Tag::bool(t.shadow));
                out.put("see_through", Tag::bool(t.see_through));
                out.put("default_background", Tag::bool(t.default_background));
                let alignment = match t.alignment {
                    Alignment::Left => "left",
                    Alignment::Center => "center",
                    Alignment::Right => "right",
                };
                out.put("alignment", Tag::string(alignment));
            }
        }
        if guest {
            if let Some(change) = self.changing {
                let mut previous = Compound::new();
                change.from.write(&mut previous, matches!(self.picture, Picture::Text(_)));
                previous.put("ticks", Tag::Long(change.elapsed));
                out.put("changing", Tag::Compound(previous));
            }
            if let Some(motion) = self.moving {
                let mut previous = Compound::new();
                place(&mut previous, motion.from.pos, motion.from.rotation);
                previous.put("ticks", Tag::Long(motion.elapsed));
                out.put("moving", Tag::Compound(previous));
            }
        }
    }

    fn read_transitions(&mut self, data: &Compound) {
        let elapsed = |old: &Compound| {
            old.get("ticks").and_then(Tag::as_i64).unwrap_or_default().clamp(-i64::from(i32::MAX), -i64::from(i32::MIN))
        };
        if self.interpolation_duration > 0
            && let Some(old) = data.compound("changing")
        {
            self.changing = Some(Transition { from: Appearance::read(old), elapsed: elapsed(old) });
        }
        if self.teleport_duration > 0
            && let Some(old) = data.compound("moving")
            && let Some(pos) = position(old)
        {
            let from = Location { pos, rotation: rotation(old) };
            self.moving = Some(Transition { from, elapsed: elapsed(old) });
        }
    }
}

impl DisplayEntity {
    pub(super) fn new(kind: Kind, pos: DVec3) -> Self {
        Self {
            pos,
            motion: DVec3::ZERO,
            on_ground: false,
            rotation: [0.; 2],
            uuid: Uuid::default(),
            tags: Tags::default(),
            body: Body::read(kind, &Compound::new(), None),
            name: None,
            glowing: false,
            properties: Self::properties(&Compound::new()),
        }
    }

    /// The command form is also the save form, with no runtime-only
    /// interpolation counters. Java writes UUID as four big-endian ints.
    pub(crate) fn tag(&self, guest: bool) -> Compound {
        let mut out = if guest { Compound::new() } else { self.properties.clone() };
        place(&mut out, self.pos, self.rotation);
        out.put("UUID", Tag::IntArray(self.uuid.ints().to_vec()));
        if !guest {
            out.put("Motion", Tag::doubles(self.motion.to_array()));
            out.put("OnGround", Tag::bool(self.on_ground));
        }
        if !guest && !self.tags.is_empty() {
            out.put("Tags", Tag::List(self.tags.iter().map(Tag::string).collect()));
        }
        if let Some(name) = &self.name {
            out.put("CustomName", component(name));
        }
        if guest && self.name_visible() {
            out.put("CustomNameVisible", Tag::bool(true));
        }
        if self.glowing {
            out.put("Glowing", Tag::bool(true));
        }
        self.body.write(&mut out, guest);
        out
    }

    /// An edit starts from the currently drawn state. A brand new entity
    /// appears immediately, even if it has a nonzero interpolation duration.
    pub(crate) fn apply(&mut self, data: &Compound, resolved: Option<Text>, fresh: bool) {
        let mut body = Body::read(self.kind(), data, resolved);
        if !fresh && let (Body::Display(d), Some(old)) = (&mut body, self.display()) {
            if d.interpolation_duration > 0 {
                d.changing = if d.appearance == old.appearance && !data.contains("start_interpolation") {
                    old.changing
                } else {
                    let delay = data.int("start_interpolation").unwrap_or(0);
                    Some(Transition { from: old.at(0.), elapsed: -i64::from(delay) })
                };
            }
            if d.teleport_duration > 0 {
                d.moving = old.moving;
            }
        }
        self.body = body;
        let pos = position(data).unwrap_or(self.pos);
        if fresh {
            (self.pos, self.rotation) = (pos, rotation(data));
        } else {
            self.move_to(pos, Some(rotation(data)));
        }
        self.tags = Tags::of(
            data.list("Tags")
                .unwrap_or_default()
                .iter()
                .filter_map(|tag| if let Tag::String(s) = tag { Some(s.as_str()) } else { None }),
        );
        self.name = data.get("CustomName").and_then(text::from_tag);
        self.glowing = data.boolean("Glowing").unwrap_or(false);
        self.on_ground = data.boolean("OnGround").unwrap_or(false);
        let motion = data.vec3("Motion").unwrap_or_default().map(|v| if v.abs() <= 10. { v } else { 0. });
        self.motion = DVec3::from_array(motion);
        self.properties = Self::properties(data);
    }

    fn properties(data: &Compound) -> Compound {
        let mut saved = Compound::new();
        if let Some(custom) = data.compound("data").filter(|c| !c.is_empty()) {
            saved.put("data", Tag::Compound(custom.clone()));
        }
        for key in ["CustomNameVisible", "NoGravity", "Silent", "HasVisualFire"] {
            if data.boolean(key) == Some(true) {
                saved.put(key, Tag::bool(true));
            }
        }
        saved.put("Invulnerable", Tag::bool(data.boolean("Invulnerable").unwrap_or(false)));
        for key in ["TicksFrozen", "invulnerable_time"] {
            if let Some(n) = data.int(key).filter(|&n| n > 0) {
                saved.put(key, Tag::Int(n));
            }
        }
        saved.put("Air", Tag::Short(data.get("Air").and_then(Tag::as_i16).unwrap_or(300)));
        saved.put("Fire", Tag::Short(data.get("Fire").and_then(Tag::as_i16).unwrap_or(-1)));
        saved.put("PortalCooldown", Tag::Int(data.int("PortalCooldown").unwrap_or_default()));
        saved.put("fall_distance", Tag::Double(data.number("fall_distance").unwrap_or_default()));
        saved
    }

    fn encode(&self, guest: bool) -> String {
        let mut data = self.tag(guest);
        data.put("id", Tag::string(self.kind().id()));
        Tag::Compound(data).to_snbt()
    }

    fn decode(s: &str, guest: bool) -> Option<Self> {
        let Tag::Compound(data) = nbt::parse_saved(s, if guest { 64 } else { nbt::MAX_DEPTH + 1 }).ok()? else {
            return None;
        };
        let kind = Kind::from_id(data.string("id")?)?;
        if guest && kind == Kind::Marker {
            return None;
        }
        let mut entity = Self::new(kind, position(&data)?);
        entity.uuid = uuid(data.get("UUID")?)?;
        entity.apply(&data, None, true);
        if guest && let Body::Display(d) = &mut entity.body {
            d.read_transitions(&data);
        }
        Some(entity)
    }
}

const KEY: &str = "displays";
const MAX_GUEST_ENTITIES: usize = 128;
// At most an eighth of the frame, including the field and JSON escapes.
const MAX_GUEST_BYTES: usize = crate::lan::MAX_FRAME / 8;

#[derive(Default)]
struct GuestBudget {
    used: usize,
    encoded: Vec<u8>,
}

impl GuestBudget {
    fn remaining(&self) -> usize {
        MAX_GUEST_BYTES - r#""displays":[]"#.len() - self.used
    }

    // Avoid copying huge components into a tag only to reject it. Stack
    // fields are cached base64, so allow headroom for their different
    // representation in SNBT. The encoded row is still checked below.
    fn could_fit(&self, e: &DisplayEntity) -> bool {
        let Some(room) = self.remaining().checked_sub(e.name.as_ref().map_or(0, |name| name.len())) else {
            return false;
        };
        match e.display().map(|d| &d.picture) {
            Some(Picture::Text(t)) => t.text.len() <= room,
            Some(Picture::Item(Some(s), _)) => {
                s.extra.is_none_or(|v| v.field().len() <= 4 * MAX_GUEST_BYTES)
                    && s.payload.is_none_or(|v| v.field().len() <= 4 * MAX_GUEST_BYTES)
            }
            _ => true,
        }
    }

    // Each row costs one comma, the first the comma before the field
    // itself. Reuse the scratch space and charge only accepted rows.
    fn take(&mut self, row: &str) -> bool {
        if row.len() >= self.remaining() {
            return false;
        }
        self.encoded.clear();
        serde_json::to_writer(&mut self.encoded, row).unwrap();
        if self.encoded.len() >= self.remaining() {
            return false;
        }
        self.used += self.encoded.len() + 1;
        true
    }
}

impl Entities {
    pub(in crate::entity) fn save_displays(&self, props: &mut BTreeMap<String, String>) {
        let stored = self.storage.chunks();
        let all = self.displays.iter().chain(stored.iter().flat_map(|c| &c.displays));
        let rows: Vec<_> = all.map(|e| Value::String(e.encode(false))).collect();
        if rows.is_empty() {
            props.remove(KEY);
        } else {
            props.insert(KEY.into(), Value::Array(rows).to_string());
        }
    }

    pub(in crate::entity) fn load_displays(&mut self, props: &BTreeMap<String, String>) {
        self.displays.clear();
        if let Some(rows) = props.get(KEY).and_then(|s| serde_json::from_str::<Vec<Value>>(s).ok()) {
            self.displays = rows.iter().filter_map(|s| DisplayEntity::decode(s.as_str()?, false)).collect();
        }
    }

    pub(in crate::entity) fn display_snapshot(&self, extras: &mut Value, center: DVec3, radius: f64) {
        // Keep just the closest candidates, then encode only those. The
        // bits of nonnegative distances sort numerically. Break ties by
        // list order so a stationary guest sees a stable set.
        let mut nearest = BinaryHeap::new();
        let mut budget = GuestBudget::default();
        for (i, e) in self.displays.iter().enumerate() {
            let distance = e.pos.distance_squared(center);
            if !matches!(e.body, Body::Marker) && distance < radius * radius && budget.could_fit(e) {
                let candidate = (distance.to_bits(), i);
                if nearest.len() < MAX_GUEST_ENTITIES {
                    nearest.push(candidate);
                } else if let Some(mut farthest) = nearest.peek_mut()
                    && candidate < *farthest
                {
                    *farthest = candidate;
                }
            }
        }
        let mut rows = Vec::new();
        for (_, i) in nearest.into_sorted_vec() {
            let e = &self.displays[i];
            if !budget.could_fit(e) {
                continue;
            }
            let row = e.encode(true);
            if budget.take(&row) {
                rows.push(Value::String(row));
            }
        }
        if !rows.is_empty() {
            extras[KEY] = Value::Array(rows);
        }
    }

    pub(in crate::entity) fn apply_display_snapshot(&mut self, extras: &Value) {
        self.displays.clear();
        let mut budget = GuestBudget::default();
        for v in extras[KEY].as_array().into_iter().flatten().take(MAX_GUEST_ENTITIES) {
            if let Some(row) = v.as_str().filter(|s| budget.take(s)) {
                self.displays.extend(DisplayEntity::decode(row, true));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn guests_get_the_nearest_map_entities_even_when_those_were_summoned_last() {
        let center = DVec3::new(500., 10., -200.);
        let mut host = Entities::new(1);
        host.spawn_display(Kind::Marker, center);
        for distance in (1..=150).rev() {
            host.spawn_display(Kind::Interaction, center + DVec3::X * f64::from(distance));
        }
        host.spawn_display(Kind::Text, center + DVec3::Y);
        let mut guest = Entities::new(2);
        guest.apply_replica_extras(&host.replica_extras(center, 160.));
        assert_eq!(guest.displays.len(), 128);
        assert_eq!(guest.displays[0].uuid, host.displays[150].uuid);
        assert_eq!(guest.displays[1].uuid, host.displays[151].uuid);
        assert_eq!(guest.displays[127].pos, center + DVec3::X * 127.);
        assert!(
            guest.displays.windows(2).all(|p| p[0].pos.distance_squared(center) <= p[1].pos.distance_squared(center))
        );
        guest.apply_replica_extras(&host.replica_extras(center + DVec3::X * 150., 1.));
        assert_eq!(guest.displays.len(), 1);
        assert_eq!(guest.displays[0].uuid, host.displays[1].uuid);
    }

    #[test]
    fn an_exact_fit_includes_the_field_name_and_array_delimiters() {
        let mut host = Entities::new(1);
        host.spawn_display(Kind::Interaction, DVec3::ZERO);
        host.spawn_display(Kind::Interaction, DVec3::Y);
        let mut name = String::from("é\\");
        host.displays[1].name = Some(name.clone().into());
        let charge = |mut extras: Value| {
            let total = serde_json::to_vec(&extras).unwrap().len();
            extras.as_object_mut().unwrap().remove(KEY);
            total - serde_json::to_vec(&extras).unwrap().len()
        };
        let room = MAX_GUEST_BYTES - charge(host.replica_extras(DVec3::ZERO, 10.));
        name.push_str(&"x".repeat(room));
        host.displays[1].name = Some(name.clone().into());
        let exact = host.replica_extras(DVec3::ZERO, 10.);
        assert_eq!(charge(exact.clone()), MAX_GUEST_BYTES);
        let mut guest = Entities::new(2);
        guest.apply_replica_extras(&exact);
        assert_eq!(guest.displays.len(), 2);
        name.push('x');
        host.displays[1].name = Some(name.into());
        guest.apply_replica_extras(&host.replica_extras(DVec3::ZERO, 10.));
        assert_eq!(guest.displays.len(), 1);
        assert_eq!(guest.displays[0].uuid, host.displays[0].uuid);
    }

    #[test]
    fn the_display_budget_counts_json_escapes_on_both_ends_and_skips_oversize_rows() {
        let mut host = Entities::new(1);
        for (i, repeats) in [40_000, 3000, 3000, 3000, 0].into_iter().enumerate() {
            host.spawn_display(Kind::Interaction, DVec3::X * i as f64);
            host.displays[i].name = Some("\\".repeat(repeats).into());
        }
        let extras = host.replica_extras(DVec3::ZERO, 10.);
        let wire = serde_json::to_vec(&extras).unwrap();
        let mut without = extras.clone();
        without.as_object_mut().unwrap().remove(KEY);
        assert!(wire.len() - serde_json::to_vec(&without).unwrap().len() <= 32 * 1024);
        let rows: Vec<_> = host.displays.iter().map(|e| e.encode(true)).collect();
        assert_eq!(extras[KEY], json!([rows[1], rows[2], rows[4]]));
        let mut guest = Entities::new(2);
        for snapshot in [serde_json::from_slice(&wire).unwrap(), json!({"displays":rows})] {
            guest.apply_replica_extras(&snapshot);
            let ids: Vec<_> = guest.displays.iter().map(|e| e.uuid).collect();
            assert_eq!(ids, [1, 2, 4].map(|i| host.displays[i].uuid));
        }
        guest.apply_replica_extras(&without);
        assert!(guest.displays.is_empty());
    }
}
