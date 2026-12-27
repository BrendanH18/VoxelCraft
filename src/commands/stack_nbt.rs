//! v1.6 Track 5: every component a stack keeps, in an item stack's NBT
//! (`ItemStack.CODEC`'s `components`), beyond the four
//! [`super::entity_nbt::stack_tag`] writes itself. With all of them in the
//! tag, `/data` moves, changes and replaces stacks as Java's does: a stack
//! copied to another slot keeps everything, one changed to another item
//! keeps the components the tag carries, and one replaced by a bare
//! `{id, count}` loses them.
//!
//! The forms are Java 26.3's component codecs (`DataComponents`):
//!
//! - `trim` `{pattern, material}`, `map_id`, `lodestone_tracker`
//!   `{target: {dimension, pos}, tracked}`, `item_name` (a translatable
//!   text component);
//! - `bundle_contents` and `container` (`[{slot, item}]`), whose stacks
//!   nest; `writable_book_content` and `written_book_content` (pages as
//!   `Filterable`s, `{raw: …}`); `banner_patterns` `[{pattern, color}]`;
//!   `pot_decorations` `{back, left, right, front}`; `fireworks` and
//!   `firework_explosion`;
//!   `rabbit/variant` and `wolf/variant`;
//! - `lock`, `can_place_on`, `can_break`, `profile` and `note_block_sound`
//!   (`inventory::extra`), whose codec forms the game already keeps as JSON.
//!
//! - v1.14 Track 6: the components of `inventory::own`, `potion_contents`,
//!   `suspicious_stew_effects`, `dyed_color` and `charged_projectiles`, which
//!   the game keeps in the item's number or in `Stack::entity_data`, and
//!   `!minecraft:name` for a component taken away.
//!
//! A beehive's bees and honey, and the other meanings the game packs into
//! one number (`Stack::entity_data`: a pre-1.15 bucket's creature, a map's
//! destination), have no single Java form here: they go in `minecraft:custom_data` as `{voxelcraft: {hive: …,
//! entity_data: …}}`, so they move with the stack, and the hive's honey also
//! as Java's `block_state` `{honey_level}`. The ominous banner's other
//! components are `custom_data`'s `ominous_banner`.

use serde_json::Value;

use super::entity_nbt::{stack_from_tag, stack_tag};
use crate::inventory::Stack;
use crate::inventory::components::{
    BannerLayer, BannerPattern, BannerPatterns, Payload, PotDecorations, Trim, TrimMaterial, TrimPattern, WrittenBook,
    dye_from_id, dye_id, rabbit_variant_from_name, rabbit_variant_name,
};
use crate::inventory::extra::Extra;
use crate::nbt::{Compound, Tag};
use crate::world::terrain::Dimension;

/// `PotDecorations`' fields, in [`PotDecorations::sides`]' order.
const POT_SIDES: [&str; 4] = ["back", "left", "right", "front"];

fn full_id(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

fn bare(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

fn dimension_id(d: Dimension) -> &'static str {
    d.id()
}

fn dimension_from_id(id: &str) -> Option<Dimension> {
    Dimension::from_id(id)
}

/// A codec's JSON as NBT: numbers as ints (or doubles), booleans as bytes.
pub(crate) fn json_tag(v: &Value) -> Tag {
    match v {
        Value::Null => Tag::Compound(Compound::new()),
        Value::Bool(b) => Tag::bool(*b),
        Value::Number(n) => match n.as_i64().and_then(|n| i32::try_from(n).ok()) {
            Some(i) => Tag::Int(i),
            None => n.as_i64().map_or_else(|| Tag::Double(n.as_f64().unwrap_or(0.0)), Tag::Long),
        },
        Value::String(s) => Tag::String(s.clone()),
        Value::Array(a) => Tag::List(a.iter().map(json_tag).collect()),
        Value::Object(o) => Tag::Compound(o.iter().map(|(k, v)| (k.clone(), json_tag(v))).collect()),
    }
}

/// [`json_tag`] the other way.
pub(crate) fn tag_json(t: &Tag) -> Value {
    match t {
        Tag::Byte(n) => Value::from(*n),
        Tag::Short(n) => Value::from(*n),
        Tag::Int(n) => Value::from(*n),
        Tag::Long(n) => Value::from(*n),
        Tag::Float(n) => serde_json::Number::from_f64(f64::from(*n)).map_or(Value::Null, Value::Number),
        Tag::Double(n) => serde_json::Number::from_f64(*n).map_or(Value::Null, Value::Number),
        Tag::String(s) => Value::String(s.clone()),
        Tag::List(l) => Value::Array(l.iter().map(tag_json).collect()),
        Tag::Compound(c) => Value::Object(c.iter().map(|(k, v)| (k.to_string(), tag_json(v))).collect()),
        Tag::ByteArray(a) => Value::Array(a.iter().map(|&n| Value::from(n)).collect()),
        Tag::IntArray(a) => Value::Array(a.iter().map(|&n| Value::from(n)).collect()),
        Tag::LongArray(a) => Value::Array(a.iter().map(|&n| Value::from(n)).collect()),
    }
}

/// A projectile or use remainder is a stack kept as JSON. Use the SNBT
/// string form of CustomData and NbtPredicate inside it, so another
/// stack's arbitrary data survives that JSON and subsequent saves.
pub(crate) fn template_json(mut tag: Tag) -> Value {
    template_data(&mut tag, Some(flatten_data));
    tag_json(&tag)
}

fn flatten_data(data: &mut Tag) {
    if matches!(data, Tag::Compound(_)) {
        *data = Tag::String(data.to_snbt());
    }
}

/// Restore the compound form before reading a template as a stack,
/// including its reserved `voxelcraft` data. Plain objects use [`json_tag`].
pub(crate) fn template_tag(v: &Value) -> Tag {
    let mut tag = json_tag(v);
    template_data(
        &mut tag,
        Some(|data| {
            if let Tag::String(text) = data
                && let Ok(compound @ Tag::Compound(_)) = crate::nbt::parse(text)
            {
                *data = compound;
            }
        }),
    );
    tag
}

/// Visit only the fields of the known component codecs. A key
/// named `custom_data` in free-form data or a text component is unrelated.
/// A template converts opaque compounds to or from SNBT. Public JSON
/// leaves them as objects and still visits every embedded stack.
fn template_data(tag: &mut Tag, visit: Option<fn(&mut Tag)>) {
    match tag {
        Tag::List(items) => {
            for item in items {
                template_data(item, visit);
            }
        }
        Tag::Compound(c) => {
            if let Some(item) = c.get_mut("item") {
                // A container entry wraps the stack with its slot.
                template_data(item, visit);
            }
            if let Some(Tag::Compound(parts)) = c.get_mut("components") {
                for (id, value) in parts.iter_mut() {
                    match (bare(id), visit) {
                        // An unsigned byte is signed in NBT but must remain
                        // positive in JSON, even in nested stacks. The reverse
                        // path reads JSON integers as Int, never as Byte.
                        ("fireworks", _) => {
                            if let Tag::Compound(f) = value
                                && let Some(duration) = f.get_mut("flight_duration")
                                && let Tag::Byte(n) = *duration
                            {
                                *duration = Tag::Int(i32::from(n as u8));
                            }
                        }
                        ("custom_data" | "bucket_entity_data" | "sulfur_cube_content", Some(convert)) => convert(value),
                        ("sulfur_cube_content", None)
                        | ("charged_projectiles" | "use_remainder" | "bundle_contents" | "container", _) => {
                            template_data(value, visit);
                        }
                        ("can_break" | "can_place_on", Some(convert)) => predicate_data(value, convert),
                        _ => {}
                    }
                }
            }
        }
        _ => {}
    }
}

fn predicate_data(tag: &mut Tag, visit: fn(&mut Tag)) {
    let predicates = match tag {
        Tag::List(predicates) => predicates.as_mut_slice(),
        one => std::slice::from_mut(one),
    };
    for predicate in predicates {
        if let Tag::Compound(c) = predicate
            && let Some(data) = c.get_mut("nbt")
        {
            visit(data);
        }
    }
}

/// The components read by [`Stack::with_own`], including stack templates.
pub(crate) fn own_json(id: &str, t: &Tag) -> Value {
    match id {
        "charged_projectiles" | "use_remainder" => template_json(t.clone()),
        _ => tag_json(t),
    }
}

/// An item for resource packs or mods, where custom data stays an object.
pub(crate) fn stack_json(stack: &Stack) -> Value {
    let mut tag = Tag::Compound(stack_tag(stack));
    template_data(&mut tag, None);
    tag_json(&tag)
}

/// v1.8 Track 3: the components `stack` carries beyond its item's
/// defaults, by full id, as JSON (a resource pack's item definitions
/// read them: `has_component`, `component`).
pub fn components_json(stack: &Stack) -> serde_json::Map<String, Value> {
    match stack_json(stack)["components"].take() {
        Value::Object(c) => c,
        _ => serde_json::Map::new(),
    }
}

/// `Filterable`'s full form.
fn filterable(text: &str) -> Tag {
    let mut c = Compound::new();
    c.put("raw", Tag::string(text));
    Tag::Compound(c)
}

/// v1.12 Track 6: a written book's page as `Filterable<Component>`'s full
/// form: the plain text, or a styled page's component.
fn filterable_page(page: &str) -> Tag {
    match crate::text::line_component(page) {
        Some(component) => {
            let mut c = Compound::new();
            c.put("raw", json_tag(&component));
            Tag::Compound(c)
        }
        None => filterable(page),
    }
}

/// Either `Filterable` form. A page may need a command source long after
/// this stack is read, even after a save and reload.
fn filtered_page(t: &Tag) -> Option<String> {
    let component = match t {
        Tag::Compound(c) if c.contains("raw") => {
            // Chat filtering is off. Both alternatives are still subject
            // to the same component codec and input size limit.
            if let Some(alternate) = c.get("filtered") {
                let page = crate::content::books::component_page(tag_json(alternate)).ok()?;
                if crate::inventory::components::java_json_len(&page)
                    > crate::inventory::components::WRITTEN_PAGE_LENGTH
                {
                    return None;
                }
            }
            c.get("raw")?
        }
        other => other,
    };
    crate::content::books::component_page(tag_json(component)).ok()
}

/// A `Filterable` string, either form.
fn filtered_text(t: &Tag) -> Option<String> {
    match t {
        Tag::String(s) => Some(s.clone()),
        Tag::Compound(c) => c.string("raw").map(str::to_string),
        _ => None,
    }
}

fn explosion_tag(e: &crate::content::fireworks::Explosion) -> Tag {
    let mut c = Compound::new();
    c.put("shape", Tag::string(e.shape.name()));
    c.put("colors", Tag::IntArray(e.colors.iter().map(|&c| c as i32).collect()));
    c.put("fade_colors", Tag::IntArray(e.fade_colors.iter().map(|&c| c as i32).collect()));
    c.put("has_trail", Tag::bool(e.trail));
    c.put("has_twinkle", Tag::bool(e.twinkle));
    Tag::Compound(c)
}

fn explosion_from(t: &Tag) -> Option<crate::content::fireworks::Explosion> {
    let c = t.as_compound()?;
    let colours = |k: &str| -> Option<Value> {
        Some(match c.get(k) {
            None => Value::Null,
            Some(t) => Value::Array(
                tag_json(t).as_array()?.iter().map(|v| Value::from(v.as_i64().map_or(0, |n| n as u32))).collect(),
            ),
        })
    };
    let flag = |k: &str| c.boolean(k).map_or(Value::Null, Value::Bool);
    crate::content::fireworks::Explosion::from_json(&serde_json::json!({
        "shape": c.string("shape")?,
        "colors": colours("colors")?,
        "fade_colors": colours("fade_colors")?,
        "has_trail": flag("has_trail"),
        "has_twinkle": flag("has_twinkle"),
    }))
}

fn stacks_list<'a>(stacks: impl Iterator<Item = &'a Stack>) -> Tag {
    Tag::List(stacks.map(|s| Tag::Compound(stack_tag(s))).collect())
}

/// BannerPatternLayers.Layer uses the same form on an item and a placed banner.
pub(super) fn banner_layer_tag(layer: &BannerLayer) -> Tag {
    let mut c = Compound::new();
    c.put("pattern", Tag::String(full_id(layer.pattern.name())));
    c.put("color", Tag::String(dye_id(layer.color)));
    Tag::Compound(c)
}

pub(super) fn banner_layer(tag: &Tag) -> Option<BannerLayer> {
    let layer = tag.as_compound()?;
    Some(BannerLayer {
        pattern: BannerPattern::from_name(bare(layer.string("pattern")?))?,
        color: dye_from_id(layer.string("color")?)?,
    })
}

/// The payload's component, by its Java id (without `minecraft:`).
fn payload_components(p: &Payload, out: &mut Compound) {
    let mut put = |k: &str, t: Tag| {
        out.put(full_id(k), t);
    };
    match p {
        Payload::Bundle(items) => put("bundle_contents", stacks_list(items.iter())),
        Payload::WritableBook(pages) => {
            // Fields at their defaults are left out, as the codec's
            // `optionalFieldOf` leaves them.
            let mut c = Compound::new();
            if !pages.is_empty() {
                c.put("pages", Tag::List(pages.iter().map(|p| filterable(p)).collect()));
            }
            put("writable_book_content", Tag::Compound(c));
        }
        Payload::WrittenBook(b) => {
            let mut c = Compound::new();
            c.put("title", filterable(&b.title));
            c.put("author", Tag::string(b.author.as_str()));
            if b.generation > 0 {
                c.put("generation", Tag::Int(i32::from(b.generation)));
            }
            if !b.pages.is_empty() {
                c.put("pages", Tag::List(b.pages.iter().map(|p| filterable_page(p)).collect()));
            }
            if b.resolved {
                c.put("resolved", Tag::bool(true));
            }
            put("written_book_content", Tag::Compound(c));
        }
        Payload::Banner(b) => {
            put("banner_patterns", Tag::List(b.layers.iter().map(banner_layer_tag).collect()));
            if let Some(base) = b.base {
                put("base_color", Tag::String(dye_id(base)));
            }
        }
        Payload::Container(slots) => {
            let entries = slots.iter().enumerate().filter_map(|(i, s)| {
                let mut c = Compound::new();
                c.put("slot", Tag::Int(i as i32));
                c.put("item", Tag::Compound(stack_tag(s.as_ref()?)));
                Some(Tag::Compound(c))
            });
            put("container", Tag::List(entries.collect()));
        }
        Payload::Fireworks(f) => {
            let mut c = Compound::new();
            c.put("flight_duration", Tag::Byte(f.flight as i8));
            c.put("explosions", Tag::List(f.explosions.iter().map(explosion_tag).collect()));
            put("fireworks", Tag::Compound(c));
        }
        Payload::Explosion(e) => put("firework_explosion", explosion_tag(e)),
        Payload::Pot(d) => {
            // `PotDecorations.CODEC`: each side's item template, by name.
            let mut c = Compound::new();
            for (name, side) in POT_SIDES.iter().zip(&d.sides) {
                if let Some(s) = side {
                    let mut item = Compound::new();
                    item.put("id", Tag::String(full_id(&crate::content::advanced_tooltip::java_id(s))));
                    c.put(*name, Tag::Compound(item));
                }
            }
            put("pot_decorations", Tag::Compound(c));
        }
        Payload::RabbitVariant(v) => put("rabbit/variant", Tag::string(rabbit_variant_name(*v).unwrap_or("brown"))),
        Payload::WolfVariant(v) => {
            put("wolf/variant", Tag::String(full_id(crate::content::wolf_variant::WolfVariant::from_index(*v).name())))
        }
        Payload::VillagerVariant(v) => put(
            "villager/variant",
            Tag::String(full_id(
                crate::inventory::components::VILLAGER_TYPES.get(usize::from(*v)).unwrap_or(&"plains"),
            )),
        ),
    }
}

/// The payload a stack's components describe, if any.
fn payload_from<'a>(c: &'a Compound, get: &dyn Fn(&str) -> Option<&'a Tag>) -> Option<Payload> {
    if let Some(Tag::List(items)) = get("bundle_contents") {
        let stacks = items.iter().filter_map(|t| stack_from_tag(t.as_compound()?)).collect();
        return Some(Payload::Bundle(stacks));
    }
    if let Some(Tag::Compound(b)) = get("writable_book_content") {
        let pages = b.list("pages").unwrap_or_default().iter().filter_map(filtered_text).collect();
        return Some(Payload::WritableBook(pages));
    }
    if let Some(Tag::Compound(b)) = get("written_book_content") {
        if let Some(title) = b.compound("title")
            && title.contains("filtered")
            && title.string("filtered")?.encode_utf16().count() > crate::inventory::components::WRITTEN_TITLE_MAX_LENGTH
        {
            return None;
        }
        return Some(Payload::WrittenBook(WrittenBook {
            title: filtered_text(b.get("title")?)?,
            author: b.string("author")?.to_string(),
            generation: match b.get("generation") {
                None => 0,
                Some(n) => u8::try_from(n.as_i64()?).ok()?,
            },
            // Reject a malformed page instead of silently dropping it and
            // changing the numbers of all the following pages.
            pages: match b.get("pages") {
                Some(Tag::List(pages)) => pages.iter().map(filtered_page).collect::<Option<_>>()?,
                Some(_) => return None,
                None => Vec::new(),
            },
            resolved: match b.get("resolved") {
                None => false,
                Some(_) => b.boolean("resolved")?,
            },
        }));
    }
    let base = get("base_color").and_then(|t| match t {
        Tag::String(s) => dye_from_id(bare(s)),
        _ => None,
    });
    let ominous = c
        .get("minecraft:custom_data")
        .and_then(Tag::as_compound)
        .and_then(|d| d.compound("voxelcraft"))
        .and_then(|v| v.boolean("ominous_banner"))
        .unwrap_or(false);
    if let Some(Tag::List(layers)) = get("banner_patterns") {
        let layers = layers.iter().filter_map(banner_layer).collect();
        return Some(Payload::Banner(BannerPatterns { base, layers, ominous }));
    }
    if base.is_some() || ominous {
        return Some(Payload::Banner(BannerPatterns { base, layers: Vec::new(), ominous }));
    }
    if let Some(Tag::List(entries)) = get("container") {
        let mut slots: Vec<Option<Stack>> = Vec::new();
        for e in entries.iter().filter_map(Tag::as_compound) {
            let (Some(slot), Some(item)) = (e.int("slot"), e.compound("item").and_then(stack_from_tag)) else {
                continue;
            };
            let Ok(slot) = usize::try_from(slot) else { continue };
            if slot >= 256 {
                continue;
            }
            if slots.len() <= slot {
                slots.resize(slot + 1, None);
            }
            slots[slot] = Some(item);
        }
        return Some(Payload::Container(slots));
    }
    if let Some(Tag::Compound(f)) = get("fireworks") {
        let explosions = f.list("explosions").unwrap_or_default().iter().map(explosion_from).collect::<Option<_>>()?;
        // ExtraCodecs.UNSIGNED_BYTE stores 128..=255 as negative NBT bytes.
        let flight = match f.get("flight_duration") {
            Some(Tag::Byte(b)) => *b as u8,
            other => other.and_then(Tag::as_i64).unwrap_or(0).clamp(0, 255) as u8,
        };
        return Some(Payload::Fireworks(crate::content::fireworks::Fireworks { flight, explosions }));
    }
    if let Some(e) = get("firework_explosion") {
        return Some(Payload::Explosion(explosion_from(e)?));
    }
    if let Some(Tag::Compound(sides)) = get("pot_decorations") {
        let mut d = PotDecorations::EMPTY;
        for (name, side) in POT_SIDES.iter().zip(d.sides.iter_mut()) {
            let id = match sides.get(name) {
                None => continue,
                Some(Tag::String(id)) => id.as_str(),
                Some(Tag::Compound(item)) => item.string("id")?,
                Some(_) => return None,
            };
            *side = Some(Stack::new(crate::java_registry::item(bare(id), "")?, 1));
        }
        return Some(Payload::Pot(Box::new(d)));
    }
    if let Some(Tag::String(v)) = get("rabbit/variant") {
        return Some(Payload::RabbitVariant(rabbit_variant_from_name(bare(v))?));
    }
    if let Some(Tag::String(v)) = get("wolf/variant") {
        return Some(Payload::WolfVariant(crate::content::wolf_variant::WolfVariant::from_name(bare(v))? as u8));
    }
    if let Some(Tag::String(v)) = get("villager/variant") {
        return Some(Payload::VillagerVariant(crate::inventory::components::villager_type_from_name(v)?));
    }
    None
}

/// Writes the components [`stack_tag`] doesn't write itself.
pub(super) fn put(stack: &Stack, out: &mut Compound) {
    // A component patch can have added bucket data to a packed stack.
    // Project only one copy before /data or an item modifier edits it.
    let mut upgraded;
    let stack = if stack.entity_data != 0 && stack.extra.is_some() {
        upgraded = *stack;
        upgraded.upgrade_bucket();
        &upgraded
    } else {
        stack
    };
    if let Some(trim) = stack.trim {
        let mut c = Compound::new();
        c.put("pattern", Tag::String(full_id(trim.pattern.name())));
        c.put("material", Tag::String(full_id(trim.material.name())));
        out.put("minecraft:trim", Tag::Compound(c));
    }
    if let Some(id) = stack.map_id {
        out.put("minecraft:map_id", Tag::Int(id as i32));
    }
    if let Some(l) = stack.lodestone {
        let mut c = Compound::new();
        if let Some((pos, d)) = l.target {
            let mut target = Compound::new();
            target.put("dimension", Tag::string(dimension_id(d)));
            target.put("pos", Tag::IntArray(vec![pos.x, pos.y, pos.z]));
            c.put("target", Tag::Compound(target));
        }
        // `tracked` is true, its default, so it is left out.
        out.put("minecraft:lodestone_tracker", Tag::Compound(c));
    }
    if let Some(name) = stack.item_name {
        let mut c = Compound::new();
        c.put("translate", Tag::string(name.key()));
        out.put("minecraft:item_name", Tag::Compound(c));
    }
    // A loaded crossbow's payload is its rocket's.
    if let Some(p) = stack.payload.filter(|_| stack.item != crate::item::Item::CHARGED_CROSSBOW) {
        payload_components(p.get(), out);
    }
    let packed = packed_components(stack, out);
    if let Some(extra) = stack.extra
        && let Value::Object(o) = extra.get().to_json()
    {
        for (k, v) in o.iter().filter(|(k, _)| *k != "custom_data") {
            if let Some(gone) = k.strip_prefix('!') {
                out.put(format!("!{}", full_id(gone)), json_tag(v));
            } else if matches!(k.as_str(), "bucket_entity_data" | "sulfur_cube_content") {
                if let Some(t) = v.as_str().and_then(|s| crate::nbt::parse(s).ok()) {
                    out.put(full_id(k), t);
                }
            } else if k == "charged_projectiles" {
                // Project typed stacks, not the JSON patch. A loaded
                // crossbow's projectiles were already written above.
                if !out.contains("minecraft:charged_projectiles") {
                    out.put(full_id(k), stacks_list(stack.charged_projectiles().iter()));
                }
            } else if k == "use_remainder"
                && let Some(item) = stack.own().and_then(|o| o.use_remainder)
            {
                out.put(full_id(k), Tag::Compound(stack_tag(&item)));
            } else {
                out.put(full_id(k), json_tag(v));
            }
        }
    }
    let mut ours = Compound::new();
    if let Some(hive) = stack.hive {
        ours.put("hive", Tag::String(hive.to_hex()));
        if !stack.removes("block_state") && out.get("minecraft:block_state").is_none() {
            let mut state = Compound::new();
            state.put("honey_level", Tag::String(hive.honey.to_string()));
            out.put("minecraft:block_state", Tag::Compound(state));
        }
    }
    if stack.entity_data != 0 && !packed {
        ours.put("entity_data", Tag::Long(i64::from(stack.entity_data)));
    }
    if stack.payload.is_some_and(|p| matches!(p.get(), Payload::Banner(b) if b.ominous)) {
        ours.put("ominous_banner", Tag::bool(true));
    }
    // v1.8 Track 1: the stack's own `custom_data`, with the game's entry.
    let mut data = stack.extra.and_then(|e| e.get().custom_data()).unwrap_or_default();
    if !ours.is_empty() {
        data.put("voxelcraft", Tag::Compound(ours));
    }
    if !data.is_empty() {
        out.put("minecraft:custom_data", Tag::Compound(data));
    }
}

/// `ExtraCodecs.RGB_COLOR_CODEC`: a number, or three from 0 to 1.
fn rgb_from(t: &Tag) -> Option<[u8; 3]> {
    match tag_json(t) {
        Value::Array(a) => {
            let part = |i: usize| a.get(i)?.as_f64().map(|f| (f.clamp(0.0, 1.0) * 255.0).floor() as u8);
            (a.len() == 3).then_some(())?;
            Some([part(0)?, part(1)?, part(2)?])
        }
        v => {
            let [.., r, g, b] = v.as_i64()?.to_be_bytes();
            Some([r, g, b])
        }
    }
}

/// v1.14 Track 6: the Java components that a stack's item or its number
/// (`Stack::entity_data`) stands for. Whether the number is one of them.
fn packed_components(stack: &Stack, out: &mut Compound) -> bool {
    use crate::item::Item;
    if let Some(contents) = stack.potion_contents() {
        out.put("minecraft:potion_contents", json_tag(&crate::inventory::own::potion_json(&contents)));
        return true;
    }
    if stack.item == Item::CHARGED_CROSSBOW {
        out.put("minecraft:charged_projectiles", stacks_list(stack.charged_projectiles().iter()));
        return true;
    }
    if stack.item == Item::SUSPICIOUS_STEW && stack.entity_data != 0 {
        out.put(
            "minecraft:suspicious_stew_effects",
            json_tag(&crate::inventory::own::stew_json(&stack.stew_effects())),
        );
        return true;
    }
    if let Some([r, g, b]) = crate::inventory::components::dyed_color(stack) {
        out.put("minecraft:dyed_color", Tag::Int(i32::from_be_bytes([0, r, g, b])));
        return true;
    }
    false
}

/// Read one extra component for both item arguments and stack NBT. Keep
/// compounds that carry arbitrary tags out of the JSON conversion.
pub(crate) fn read_extra(extra: &mut Extra, id: &str, t: &Tag) -> Result<bool, String> {
    match (id, t) {
        ("custom_data", Tag::Compound(data)) => extra.set_custom_data(data.clone()),
        ("bucket_entity_data", Tag::Compound(_)) => extra.bucket_entity_data = Some(t.to_snbt()),
        ("sulfur_cube_content", Tag::Compound(_)) => extra.sulfur_cube_content = Some(t.to_snbt()),
        ("can_break" | "can_place_on", _) => {
            let mut predicates = t.clone();
            predicate_data(&mut predicates, flatten_data);
            return extra.set_json(id, &tag_json(&predicates));
        }
        _ => return extra.set_json(id, &tag_json(t)),
    }
    Ok(true)
}

/// Reads [`put`]'s components onto `stack`; what doesn't read is left off.
pub(super) fn read(stack: &mut Stack, c: &Compound) {
    let get = |k: &str| c.get(&format!("minecraft:{k}")).or_else(|| c.get(k));
    if let Some(Tag::Compound(t)) = get("trim") {
        let pattern = t.string("pattern").and_then(|p| TrimPattern::from_name(bare(p)));
        let material = t.string("material").and_then(|m| TrimMaterial::from_name(bare(m)));
        if let (Some(pattern), Some(material)) = (pattern, material) {
            stack.trim = Some(Trim { pattern, material });
        }
    }
    if let Some(id) = get("map_id").and_then(Tag::as_i64) {
        stack.map_id = u32::try_from(id).ok();
    }
    if let Some(Tag::Compound(l)) = get("lodestone_tracker") {
        let target = l.compound("target").and_then(|t| {
            let d = dimension_from_id(t.string("dimension")?)?;
            match t.get("pos")? {
                Tag::IntArray(p) if p.len() == 3 => Some((glam::IVec3::new(p[0], p[1], p[2]), d)),
                // BlockPos.CODEC also accepts a list, as in a JSON stack template.
                Tag::List(p) if p.len() == 3 => {
                    let coord = |i: usize| i32::try_from(p[i].as_i64()?).ok();
                    Some((glam::IVec3::new(coord(0)?, coord(1)?, coord(2)?), d))
                }
                _ => None,
            }
        });
        stack.lodestone = Some(crate::inventory::Lodestone { target });
    }
    if let Some(p) = payload_from(c, &get).filter(Payload::is_valid) {
        stack.payload = if matches!(p, Payload::WrittenBook(_)) {
            p.intern_with_limit(crate::inventory::components::MAX_FIELD)
        } else {
            p.intern()
        };
    }
    let mut extra = Extra::default();
    for id in crate::inventory::extra::MODELLED {
        if let Some(t) = get(id) {
            let _ = read_extra(&mut extra, id, t);
        }
    }
    stack.extra = extra.intern();
    if let Some(rgb) = get("dyed_color").and_then(rgb_from)
        && crate::inventory::components::dyeable(stack.item)
    {
        *stack = crate::inventory::components::with_dyed_color(*stack, Some(rgb));
    }
    // v1.14 Track 6: the components of `inventory::own`.
    for id in crate::inventory::own::KINDS {
        let value = get(id).map(|t| own_json(id, t));
        let gone = || c.get(&format!("!minecraft:{id}")).or_else(|| c.get(&format!("!{id}"))).is_some();
        if (value.is_some() || gone())
            && let Ok(with) = stack.with_own(id, value.as_ref())
        {
            *stack = with;
        }
    }
    if let Some(ours) = get("custom_data").and_then(Tag::as_compound).and_then(|d| d.compound("voxelcraft")) {
        if let Some(hive) = ours.string("hive").and_then(crate::world::bees::HiveItem::from_hex) {
            // A hive already stores its honey. Don't give it a second
            // component on the round trip through `put` above.
            if let Some(props) = stack.own().and_then(|o| o.block_state.as_ref())
                && props.len() == 1
                && props.get("honey_level") == Some(&hive.honey.to_string())
            {
                *stack = stack.without_own("block_state");
            }
            stack.hive = Some(hive.intern());
        }
        if let Some(n) = ours.get("entity_data").and_then(Tag::as_i64) {
            stack.entity_data = u32::try_from(n).unwrap_or(0);
            stack.upgrade_bucket();
        }
    }
}
