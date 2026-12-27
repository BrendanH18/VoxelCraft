//! v1.7 Track 3 and v1.8 Track 3 (DEF-05, the resource half): a resource
//! pack's block and item models, as Java 26.3 reads and bakes them.
//!
//! The game draws its blocks and items from its own tables, so a pack's
//! `blockstates/`, `models/` and `items/` files are resolved here against
//! Java's own files (`tests/fixtures/java/26.3/resource_pack_models.json.zlib`,
//! [`vanilla`]) and baked into quads only where a selected pack changes the
//! result:
//!
//! - **blocks**: every block state's Java id and properties
//!   ([`crate::commands::blocks`]) pick its variants or multipart parts from
//!   the top-most `blockstates/<id>.json` (`BlockStateModelDispatcher`); a
//!   state is taken over when that file, or any model in the chosen models'
//!   parent chains, comes from a pack. Its models are resolved
//!   (`ResolvedModel`: the first `elements`, `ambientocclusion` and
//!   `display` down the chain, `TextureSlots` for `#` references) and baked
//!   as `FaceBakery.bakeQuad` bakes them, turned by the variant's `x`, `y`
//!   and `z` (with `uvlock`), once per distinct (model, rotation, tint
//!   sources): the chunk mesher draws a taken-over state's precomputed
//!   faces ([`Blocks`]) and nothing of the game's own shape, and every
//!   other state as before. v1.8 Track 3: a block whose Java properties
//!   the game works out from its neighbours while meshing (a fence's
//!   arms, a wall's sides; [`Derived`]) has a model per combination of
//!   them, picked in the mesher from the neighbours ([`Blocks::model_at`]);
//!   a face's `tintindex` picks the block's `BlockColors` source
//!   ([`tint_sources`]); an element's `light_emission` and the model's
//!   `ambientocclusion` reach the mesher's light; and falling and
//!   piston-moved blocks are drawn from the same models ([`loose_quads`]);
//! - **items** (`items.rs`): every `items/<id>.json` definition
//!   (`minecraft:model`, `condition`, `select`, `range_dispatch`,
//!   `composite`, `empty`) is parsed into a tree whose leaves are baked
//!   models ([`Items`]), again only where a pack supplies the definition
//!   or a model in a leaf's chain. v1.8 Track 3: the tree is evaluated for
//!   the stack where it is drawn ([`View`]: the display context and who
//!   holds it) with the world's and the local player's state ([`Scene`]),
//!   and gives [`Shown`]: nothing (`minecraft:empty`), one sprite, or a
//!   mesh of every layer and model with their tints and each context's
//!   display transform;
//! - **textures** a model names that the game has no layer for (a pack's
//!   own textures) get the reserved layers [`TEX`]..[`TEX_END`] (v1.7's
//!   reservation) and then [`TEX2`]..[`TEX2_END`] (v1.8 Track 3's), written
//!   by the renderer with the other pack textures.
//!
//! What the game's renderer can't take is left out and listed in the
//! tracks' verification records (entity-drawn blocks, models with more
//! faces than the face table holds, and so on).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};

use glam::{Mat3, Vec3};
use serde_json::Value;

use super::stack::{Found, Stack};
use crate::mesh::material::Coverage;
use crate::world::biome_tint::TintKind;
use crate::world::block::{Block, RenderKind, STATE_CAPACITY};

mod items;
pub(crate) mod state;

pub use items::*;
pub use state::{Derived, Props, TintSource, redstone_colour, stored, tint_sources};

/// The first texture layer of the v1.7 Track 3 reservation (5072..5199).
pub const TEX: u16 = 5072;
/// One past the reservation's last layer.
pub const TEX_END: u16 = 5200;
/// The reservation's last layer is never written: it keeps the game's
/// missing-texture art, for a texture neither a pack nor the game has.
pub const MISSING: u16 = TEX_END - 1;
/// v1.8 Track 3's reservation (5201..5329), taken once the first is full:
/// tinted and untinted copies of a pack's texture each take a layer.
pub const TEX2: u16 = 5201;
/// One past the second reservation's last layer.
pub const TEX2_END: u16 = 5329;

/// Faces the terrain shader's table can name past the game's own (a quad's
/// face index has 18 bits).
pub const MAX_FACES: usize = (1 << 18) - 8192;

// v1.13 Track 8: Java has no limits of its own here. These are far past what
// a real pack holds and keep a mod's few kilobytes from asking for hours.

/// The elements of one model.
const MAX_ELEMENTS: usize = 8192;
/// The models one block state can choose from, its multipart parts' together.
const MAX_CHOICES: usize = 2048;
/// The texture slots all models inherit together, each counted once for
/// every model it reaches.
const MAX_SLOTS: usize = 1 << 22;

// --------------------------------------------------------------------------
// Java's own files

/// Java 26.3's blockstates, models and item definitions, by name.
pub struct Vanilla {
    pub blockstates: serde_json::Map<String, Value>,
    pub models: serde_json::Map<String, Value>,
    pub items: serde_json::Map<String, Value>,
}

/// The built-in pack's model files, read once (only when packs are applied).
pub fn vanilla() -> &'static Vanilla {
    static V: LazyLock<Vanilla> = LazyLock::new(|| {
        let bytes = include_bytes!("../../tests/fixtures/java/26.3/resource_pack_models.json.zlib");
        let json = miniz_oxide::inflate::decompress_to_vec_zlib(bytes).expect("resource_pack_models.json.zlib");
        let mut v: Value = serde_json::from_slice(&json).expect("resource_pack_models.json");
        let mut take = |k: &str| match v[k].take() {
            Value::Object(m) => m,
            _ => serde_json::Map::new(),
        };
        Vanilla { blockstates: take("blockstates"), models: take("models"), items: take("items") }
    });
    &V
}

/// Where model files come from: the selected packs over Java's own.
pub trait Files {
    /// `assets/<namespace>/<path>` parsed, and whether a pack (not the
    /// built-in one) supplied it.
    fn json(&self, namespace: &str, path: &str) -> Option<(Value, bool)>;
    /// A pack's `assets/<namespace>/<path>` (a texture), when a pack rather
    /// than the built-in one wins.
    fn pack_bytes(&self, namespace: &str, path: &str) -> Option<Vec<u8>>;
    /// The item definitions the packs hold (`namespace:path` of each
    /// `items/<path>.json`): those under names Java has none for are
    /// baked too, for stacks whose `item_model` component names them.
    fn item_ids(&self) -> Vec<String> {
        Vec::new()
    }
    /// v1.13 Track 8: whether mods are among the packs, whose textures then
    /// use the layers no mod's block or item has.
    fn has_mods(&self) -> bool {
        false
    }
}

/// Java's own copy of `path` (in the `minecraft` namespace).
pub fn vanilla_json(namespace: &str, path: &str) -> Option<Value> {
    if namespace != "minecraft" {
        return None;
    }
    let v = vanilla();
    let name = path.strip_suffix(".json")?;
    let (map, rest) = if let Some(r) = name.strip_prefix("blockstates/") {
        (&v.blockstates, r)
    } else if let Some(r) = name.strip_prefix("models/") {
        (&v.models, r)
    } else {
        (&v.items, name.strip_prefix("items/")?)
    };
    map.get(rest).cloned()
}

impl Files for Stack {
    fn json(&self, namespace: &str, path: &str) -> Option<(Value, bool)> {
        match self.get(namespace, path)? {
            Found::Vanilla => vanilla_json(namespace, path).map(|v| (v, false)),
            Found::Pack { id, bytes } => match serde_json::from_slice(&bytes) {
                Ok(v) => Some((v, true)),
                Err(e) => {
                    log::warn!("Pack {id}: can't read assets/{namespace}/{path}: {e}");
                    None
                }
            },
        }
    }

    fn pack_bytes(&self, namespace: &str, path: &str) -> Option<Vec<u8>> {
        self.get_bytes(namespace, path)
    }

    fn item_ids(&self) -> Vec<String> {
        // `namespace:path`, sorted as text.
        let mut ids: Vec<String> =
            self.list("items", ".json").into_iter().map(|(ns, path)| format!("{ns}:{path}")).collect();
        ids.sort();
        ids
    }

    fn has_mods(&self) -> bool {
        Stack::has_mods(self)
    }
}

/// `Identifier.parse`: `namespace:path`, `minecraft` by default.
pub fn split_id(id: &str) -> (&str, &str) {
    id.split_once(':').unwrap_or(("minecraft", id))
}

fn full_id(id: &str) -> String {
    let (ns, path) = split_id(id);
    format!("{ns}:{path}")
}

// --------------------------------------------------------------------------
// Directions

/// Java's direction names by the game's face index (+X east, -X west, +Y
/// up, -Y down, +Z south, -Z north).
pub const FACE_NAMES: [&str; 6] = ["east", "west", "up", "down", "south", "north"];

/// The game's face index of a Java direction name.
pub fn face_of(name: &str) -> Option<u8> {
    FACE_NAMES.iter().position(|&n| n == name).map(|i| i as u8)
}

const NORMALS: [Vec3; 6] = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z];

/// `FaceInfo`: each face's four vertices as (max x?, max y?, max z?).
const FACE_INFO: [[[bool; 3]; 4]; 6] = [
    // East.
    [[true, true, true], [true, false, true], [true, false, false], [true, true, false]],
    // West.
    [[false, true, false], [false, false, false], [false, false, true], [false, true, true]],
    // Up.
    [[false, true, false], [false, true, true], [true, true, true], [true, true, false]],
    // Down.
    [[false, false, true], [false, false, false], [true, false, false], [true, false, true]],
    // South.
    [[false, true, true], [false, false, true], [true, false, true], [true, true, true]],
    // North.
    [[true, true, false], [true, false, false], [false, false, false], [false, true, false]],
];

/// `Direction.getApproximateNearest` / `findClosestDirection`: the face
/// whose normal is nearest `v` (`None` for a zero or non-finite vector).
fn nearest(v: Vec3) -> Option<u8> {
    if !v.is_finite() {
        return None;
    }
    let mut best = None;
    let mut closest = 0.0;
    // Java's `Direction.values()` order: down, up, north, south, west, east.
    for f in [3u8, 2, 5, 4, 1, 0] {
        let p = v.dot(NORMALS[usize::from(f)]);
        if p >= 0.0 && p > closest {
            closest = p;
            best = Some(f);
        }
    }
    best
}

/// A rotation by `q` quarter turns times `sign` about `axis`, exactly.
fn quarter(axis: usize, q: u8, sign: f32) -> Mat3 {
    let (c, s) = match q % 4 {
        0 => (1.0, 0.0),
        1 => (0.0, 1.0),
        2 => (-1.0, 0.0),
        _ => (0.0, -1.0),
    };
    let s = s * sign;
    match axis {
        0 => Mat3::from_cols(Vec3::X, Vec3::new(0.0, c, s), Vec3::new(0.0, -s, c)),
        1 => Mat3::from_cols(Vec3::new(c, 0.0, -s), Vec3::Y, Vec3::new(s, 0.0, c)),
        _ => Mat3::from_cols(Vec3::new(c, s, 0.0), Vec3::new(-s, c, 0.0), Vec3::Z),
    }
}

/// A blockstate variant's turn (`Variant.SimpleModelState`): quarter turns
/// about x, y and z and `uvlock`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Rotation {
    pub x: u8,
    pub y: u8,
    pub z: u8,
    pub uvlock: bool,
}

impl Rotation {
    /// `Quadrant.fromXYZAngles`: `BLOCK_ROT_X_*` (a negative turn about
    /// x), then y's, then z's.
    pub fn matrix(self) -> Mat3 {
        quarter(2, self.z, -1.0) * quarter(1, self.y, -1.0) * quarter(0, self.x, -1.0)
    }

    fn is_identity(self) -> bool {
        self.x.is_multiple_of(4) && self.y.is_multiple_of(4) && self.z.is_multiple_of(4)
    }
}

/// `BlockMath`'s `VANILLA_UV_TRANSFORM_LOCAL_TO_GLOBAL`.
fn local_to_global(face: u8) -> Mat3 {
    match face {
        0 => quarter(1, 1, 1.0),
        1 => quarter(1, 1, -1.0),
        5 => quarter(1, 2, 1.0),
        2 => quarter(0, 1, -1.0),
        3 => quarter(0, 1, 1.0),
        _ => Mat3::IDENTITY,
    }
}

/// `BlockModelRotation.WithUvLock.inverseFaceTransformation`: the inverse
/// of `BlockMath.getFaceTransformation(rotation, face)`.
fn uvlock_transform(m: Mat3, face: u8) -> Mat3 {
    let action = m * local_to_global(face);
    let n = action * Vec3::Z;
    let side = nearest(n).unwrap_or(4);
    let f = local_to_global(side).transpose() * action;
    f.transpose()
}

// --------------------------------------------------------------------------
// Models

/// A texture slot's contents (`TextureSlots.SlotContents`).
#[derive(Clone, Debug, PartialEq)]
enum Slot {
    Ref(String),
    Sprite { id: String, translucent: bool },
}

/// An element's turn (`CuboidRotation`): about `origin` (blocks) by `m`
/// (rescaled when asked).
#[derive(Clone, Copy, Debug)]
struct ElementRotation {
    origin: Vec3,
    m: Mat3,
}

/// An element face (`CuboidFace`).
#[derive(Clone, Debug)]
struct Face {
    cull: Option<u8>,
    tint: i32,
    texture: String,
    uv: Option<[f32; 4]>,
    rotation: u8,
}

/// A model element (`CuboidModelElement`), from and to in sixteenths.
#[derive(Clone, Debug)]
struct Element {
    from: Vec3,
    to: Vec3,
    rotation: Option<ElementRotation>,
    shade: Option<u8>,
    emission: u8,
    faces: Vec<(u8, Face)>,
}

/// A display transform (`ItemTransform`): rotation in degrees, translation
/// in sixteenths (clamped to ±80), scale (clamped to ±4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DisplayTransform {
    pub rotation: [f32; 3],
    pub translation: [f32; 3],
    pub scale: [f32; 3],
}

impl DisplayTransform {
    /// `ItemTransform.NO_TRANSFORM`.
    pub const NONE: DisplayTransform = DisplayTransform { rotation: [0.0; 3], translation: [0.0; 3], scale: [1.0; 3] };
}

/// One model file (`CuboidModel`'s JSON).
#[derive(Clone, Debug)]
struct Model {
    parent: Option<String>,
    textures: Vec<(String, Slot)>,
    elements: Option<Arc<Vec<Element>>>,
    ao: Option<bool>,
    front_light: Option<bool>,
    display: Vec<(String, DisplayTransform)>,
    from_pack: bool,
}

fn vec3(v: &Value) -> Result<Vec3, String> {
    let a = v.as_array().filter(|a| a.len() == 3).ok_or("expected 3 numbers")?;
    let n = |i: usize| a[i].as_f64().map(|f| f as f32).ok_or("expected a number");
    Ok(Vec3::new(n(0)?, n(1)?, n(2)?))
}

fn parse_rotation(r: &Value) -> Result<ElementRotation, String> {
    let origin = vec3(&r["origin"])? * 0.0625;
    let deg = std::f32::consts::PI / 180.0;
    let m = if r.get("axis").is_some() || r.get("angle").is_some() {
        let angle = r["angle"].as_f64().ok_or("rotation without angle")? as f32;
        let axis = match r["axis"].as_str().map(str::to_ascii_lowercase).as_deref() {
            Some("x") => Vec3::X,
            Some("y") => Vec3::Y,
            Some("z") => Vec3::Z,
            _ => return Err("invalid rotation axis".into()),
        };
        if angle == 0.0 { Mat3::IDENTITY } else { Mat3::from_axis_angle(axis, angle * deg) }
    } else if ["x", "y", "z"].iter().any(|k| r.get(k).is_some()) {
        let a = |k: &str| r.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32 * deg;
        // `Matrix4f.rotationZYX(z, y, x)`.
        Mat3::from_rotation_z(a("z")) * Mat3::from_rotation_y(a("y")) * Mat3::from_rotation_x(a("x"))
    } else {
        return Err("rotation without axis and angle or x, y and z".into());
    };
    let rescale = r.get("rescale").and_then(Value::as_bool).unwrap_or(false);
    let m = if rescale && m != Mat3::IDENTITY {
        let s = |axis: Vec3| {
            let t = m * axis;
            1.0 / t.x.abs().max(t.y.abs()).max(t.z.abs())
        };
        m * Mat3::from_diagonal(Vec3::new(s(Vec3::X), s(Vec3::Y), s(Vec3::Z)))
    } else {
        m
    };
    Ok(ElementRotation { origin, m })
}

fn parse_element(e: &Value) -> Result<Element, String> {
    let from = vec3(&e["from"])?;
    let to = vec3(&e["to"])?;
    for v in [from, to] {
        if v.min_element() < -16.0 || v.max_element() > 32.0 {
            return Err(format!("element bounds {v} beyond -16..32"));
        }
    }
    let rotation = match e.get("rotation") {
        Some(r) => Some(parse_rotation(r)?),
        None => None,
    };
    let shade = match e.get("shade_direction_override") {
        Some(v) => Some(v.as_str().and_then(face_of).ok_or("unknown shade direction override")?),
        None => None,
    };
    let emission = match e.get("light_emission") {
        Some(v) => v.as_u64().filter(|&n| n <= 15).ok_or("light_emission must be 0 to 15")? as u8,
        None => 0,
    };
    let mut faces = Vec::new();
    for (name, f) in e["faces"].as_object().ok_or("element without faces")? {
        let dir = face_of(name).ok_or_else(|| format!("unknown facing {name}"))?;
        let texture = f["texture"].as_str().ok_or("face without texture")?.to_string();
        let uv = match f.get("uv") {
            Some(uv) => {
                let a = uv.as_array().filter(|a| a.len() == 4).ok_or("expected 4 uv values")?;
                let n = |i: usize| a[i].as_f64().map(|f| f as f32).ok_or("expected a number");
                Some([n(0)?, n(1)?, n(2)?, n(3)?])
            }
            None => None,
        };
        let rotation = match f.get("rotation").map(|r| r.as_i64().ok_or("rotation must be a number")) {
            Some(r) => match r?.rem_euclid(360) {
                0 => 0,
                90 => 1,
                180 => 2,
                270 => 3,
                d => return Err(format!("invalid face rotation {d}")),
            },
            None => 0,
        };
        let cull = f.get("cullface").and_then(Value::as_str).and_then(face_of);
        let tint = f.get("tintindex").and_then(Value::as_i64).unwrap_or(-1) as i32;
        faces.push((dir, Face { cull, tint, texture, uv, rotation }));
    }
    if faces.is_empty() {
        return Err("element without faces".into());
    }
    // `Direction` order, so faces bake as Java's `EnumMap` iterates them.
    faces.sort_by_key(|(d, _)| [3u8, 2, 5, 4, 1, 0].iter().position(|x| x == d));
    Ok(Element { from, to, rotation, shade, emission, faces })
}

fn parse_transform(v: &Value) -> DisplayTransform {
    let get = |k: &str, default: [f32; 3]| vec3(&v[k]).map(|v| v.to_array()).unwrap_or(default);
    DisplayTransform {
        rotation: get("rotation", [0.0; 3]),
        translation: get("translation", [0.0; 3]).map(|t| t.clamp(-80.0, 80.0)),
        scale: get("scale", [1.0; 3]).map(|s| s.clamp(-4.0, 4.0)),
    }
}

impl Model {
    fn parse(v: &Value, from_pack: bool) -> Result<Model, String> {
        let mut textures = Vec::new();
        if let Some(t) = v.get("textures").and_then(Value::as_object) {
            for (slot, value) in t {
                let s = match value {
                    Value::String(s) if s.starts_with('#') => Slot::Ref(s[1..].to_string()),
                    Value::String(s) => Slot::Sprite { id: full_id(s), translucent: false },
                    Value::Object(o) => Slot::Sprite {
                        id: full_id(o.get("sprite").and_then(Value::as_str).ok_or("texture without sprite")?),
                        translucent: o.get("force_translucent").and_then(Value::as_bool).unwrap_or(false),
                    },
                    _ => return Err(format!("bad texture {slot}")),
                };
                textures.push((slot.clone(), s));
            }
        }
        let elements = match v.get("elements") {
            Some(Value::Array(a)) if a.len() > MAX_ELEMENTS => {
                return Err(format!("{} elements are more than {MAX_ELEMENTS}", a.len()));
            }
            Some(Value::Array(a)) => Some(Arc::new(a.iter().map(parse_element).collect::<Result<Vec<_>, _>>()?)),
            Some(_) => return Err("elements must be a list".into()),
            None => None,
        };
        let mut display: Vec<(String, DisplayTransform)> = v
            .get("display")
            .and_then(Value::as_object)
            .map(|d| d.iter().map(|(k, t)| (k.clone(), parse_transform(t))).collect())
            .unwrap_or_default();
        // `ItemTransforms.Deserializer`: a file that places the right hand
        // and not the left places the left as the right.
        for (left, right) in
            [("thirdperson_lefthand", "thirdperson_righthand"), ("firstperson_lefthand", "firstperson_righthand")]
        {
            if !display.iter().any(|(k, _)| k == left)
                && let Some(&(_, t)) = display.iter().find(|(k, _)| k == right)
            {
                display.push((left.to_string(), t));
            }
        }
        Ok(Model {
            parent: v.get("parent").and_then(Value::as_str).map(full_id),
            textures,
            elements,
            ao: v.get("ambientocclusion").and_then(Value::as_bool),
            front_light: v.get("gui_light").and_then(Value::as_str).map(|s| s == "front"),
            display,
            from_pack,
        })
    }
}

/// A model with its parent chain resolved (`ResolvedModel`).
#[derive(Clone, Debug)]
pub struct Resolved {
    elements: Option<Arc<Vec<Element>>>,
    /// Each slot's sprite (`namespace:path`) and `force_translucent`.
    textures: HashMap<String, (String, bool)>,
    pub ambient_occlusion: bool,
    pub front_light: bool,
    pub display: HashMap<String, DisplayTransform>,
    /// The chain ends in `builtin/generated` (an `item/generated` sprite).
    pub generated: bool,
    /// A pack supplied a model in the chain.
    pub from_pack: bool,
}

impl Resolved {
    /// A slot's sprite, `#` or not.
    pub fn texture(&self, slot: &str) -> Option<&str> {
        self.textures.get(slot.strip_prefix('#').unwrap_or(slot)).map(|(s, _)| s.as_str())
    }

    /// Whether the model has elements.
    pub fn has_elements(&self) -> bool {
        self.elements.as_ref().is_some_and(|e| !e.is_empty())
    }

    /// The display transform for Java's context name (`gui`, `ground`,
    /// `fixed`, `firstperson_righthand`, `thirdperson_righthand`,
    /// `on_shelf`, ...), `NO_TRANSFORM` when no model in the chain sets it.
    pub fn transform(&self, context: &str) -> DisplayTransform {
        self.display.get(context).copied().unwrap_or(DisplayTransform::NONE)
    }
}

/// Gives each slot of `refs` the sprite its references lead to. One that
/// leads nowhere or round in a circle stays without. Each reference is
/// followed once.
fn follow_references(refs: &HashMap<String, String>, values: &mut HashMap<String, (String, bool)>) {
    let mut done: std::collections::HashSet<&str> = Default::default();
    for slot in refs.keys() {
        let mut path: Vec<&str> = Vec::new();
        let mut at = slot.as_str();
        while let Some(next) = refs.get(at).filter(|_| !values.contains_key(at) && done.insert(at)) {
            path.push(at);
            at = next;
        }
        if let Some(found) = values.get(at).cloned() {
            values.extend(path.into_iter().map(|slot| (slot.to_string(), found.clone())));
        }
    }
}

/// Reads and resolves models, each file once.
pub struct Resolver<'a, F: Files + ?Sized> {
    files: &'a F,
    models: HashMap<String, Option<Arc<Model>>>,
    resolved: HashMap<String, Option<Arc<Resolved>>>,
    /// How many of [`MAX_SLOTS`] are left.
    slots: usize,
    /// Problems met, for the log.
    pub warnings: Vec<String>,
}

impl<'a, F: Files + ?Sized> Resolver<'a, F> {
    pub fn new(files: &'a F) -> Self {
        Resolver { files, models: HashMap::new(), resolved: HashMap::new(), slots: MAX_SLOTS, warnings: Vec::new() }
    }

    fn model(&mut self, id: &str) -> Option<Arc<Model>> {
        if let Some(m) = self.models.get(id) {
            return m.clone();
        }
        let (ns, path) = split_id(id);
        let m = self.files.json(ns, &format!("models/{path}.json")).and_then(|(v, from_pack)| {
            Model::parse(&v, from_pack).map(Arc::new).map_err(|e| self.warnings.push(format!("model {id}: {e}"))).ok()
        });
        self.models.insert(id.to_string(), m.clone());
        m
    }

    /// The model `id` with its parents (`None` when it, or a parent, is
    /// missing or broken, or the chain loops).
    pub fn resolve(&mut self, id: &str) -> Option<Arc<Resolved>> {
        let id = full_id(id);
        if let Some(r) = self.resolved.get(&id) {
            return r.clone();
        }
        let r = self.resolve_uncached(&id).map(Arc::new);
        self.resolved.insert(id, r.clone());
        r
    }

    fn resolve_uncached(&mut self, id: &str) -> Option<Resolved> {
        let mut chain: Vec<Arc<Model>> = Vec::new();
        let mut generated = false;
        let mut at = id.to_string();
        loop {
            if at == "minecraft:builtin/generated" {
                generated = true;
                break;
            }
            if chain.len() >= 64 {
                self.warnings.push(format!("model {id}: parent chain too long or looping"));
                return None;
            }
            let Some(m) = self.model(&at) else {
                if at != id {
                    self.warnings.push(format!("model {id}: missing parent {at}"));
                }
                return None;
            };
            let parent = m.parent.clone();
            chain.push(m);
            match parent {
                Some(p) => at = p,
                None => break,
            }
        }
        let slots = chain.iter().map(|m| m.textures.len() + m.display.len()).sum::<usize>();
        let Some(left) = self.slots.checked_sub(slots) else {
            self.warnings.push(format!("model {id}: left out, since the models before it have too many textures"));
            return None;
        };
        self.slots = left;
        // `TextureSlots.Resolver`: the root's slots first, each model's
        // over its parents'; then references resolved until none change.
        let mut values: HashMap<String, (String, bool)> = HashMap::new();
        let mut refs: HashMap<String, String> = HashMap::new();
        for m in chain.iter().rev() {
            for (slot, s) in &m.textures {
                match s {
                    Slot::Sprite { id, translucent } => {
                        refs.remove(slot);
                        values.insert(slot.clone(), (id.clone(), *translucent));
                    }
                    Slot::Ref(target) => {
                        values.remove(slot);
                        refs.insert(slot.clone(), target.clone());
                    }
                }
            }
        }
        follow_references(&refs, &mut values);
        let mut display = HashMap::new();
        for m in chain.iter().rev() {
            for (k, t) in &m.display {
                display.insert(k.clone(), *t);
            }
        }
        Some(Resolved {
            elements: chain.iter().find_map(|m| m.elements.clone()),
            textures: values,
            ambient_occlusion: chain.iter().find_map(|m| m.ao).unwrap_or(true),
            front_light: chain.iter().find_map(|m| m.front_light).unwrap_or(false),
            display,
            generated,
            from_pack: chain.iter().any(|m| m.from_pack),
        })
    }
}

// --------------------------------------------------------------------------
// Baking

/// One baked face (`BakedQuad`).
#[derive(Clone, Debug, PartialEq)]
pub struct Quad {
    /// Vertices in blocks (a block is 0..1), in Java's order.
    pub pos: [Vec3; 4],
    /// UVs in texture units (0..1).
    pub uv: [[f32; 2]; 4],
    /// The quad's direction (`calculateFacing`; up when it has none).
    pub dir: u8,
    /// `shade_direction_override` (unturned, as Java keeps it).
    pub shade: Option<u8>,
    /// The cullface, turned with the model.
    pub cull: Option<u8>,
    pub tint: i32,
    /// The sprite (`namespace:path`) and `force_translucent`.
    pub texture: (String, bool),
    /// Turned by its element's rotation.
    pub turned: bool,
    pub emission: u8,
}

/// `FaceBakery.defaultFaceUV`, in sixteenths.
fn default_uv(from: Vec3, to: Vec3, face: u8) -> [f32; 4] {
    match face {
        3 => [from.x, 16.0 - to.z, to.x, 16.0 - from.z],
        2 => [from.x, from.z, to.x, to.z],
        5 => [16.0 - to.x, 16.0 - to.y, 16.0 - from.x, 16.0 - from.y],
        4 => [from.x, 16.0 - to.y, to.x, 16.0 - from.y],
        1 => [from.z, 16.0 - to.y, to.z, 16.0 - from.y],
        _ => [16.0 - to.z, 16.0 - to.y, 16.0 - from.z, 16.0 - from.y],
    }
}

/// `FaceBakery.recalculateWinding`: the vertices reordered to `FaceInfo`'s
/// order for `dir` over their bounds.
fn rewind(pos: &mut [Vec3; 4], uv: &mut [[f32; 2]; 4], dir: u8) {
    let min = pos.iter().fold(Vec3::splat(999.0), |a, &p| a.min(p));
    let max = pos.iter().fold(Vec3::splat(-999.0), |a, &p| a.max(p));
    for (k, info) in FACE_INFO[usize::from(dir)].iter().enumerate() {
        let want = Vec3::new(
            if info[0] { max.x } else { min.x },
            if info[1] { max.y } else { min.y },
            if info[2] { max.z } else { min.z },
        );
        let Some(found) = (k..4).find(|&i| pos[i] == want) else { return };
        pos.swap(k, found);
        uv.swap(k, found);
    }
}

/// Bakes `model` turned by `rot` (`UnbakedCuboidGeometry.bake`).
pub fn bake(model: &Resolved, rot: Rotation) -> Vec<Quad> {
    let mut out = Vec::new();
    let Some(elements) = &model.elements else { return out };
    let m = rot.matrix();
    let turned_model = !rot.is_identity();
    let centre = Vec3::splat(0.5);
    for e in elements.iter() {
        let (from, to) = (e.from, e.to);
        let (mut dx, mut dy, mut dz) = (true, true, true);
        if from.x == to.x {
            dy = false;
            dz = false;
        }
        if from.y == to.y {
            dx = false;
            dz = false;
        }
        if from.z == to.z {
            dx = false;
            dy = false;
        }
        for (dir, face) in &e.faces {
            let draw = match dir / 2 {
                0 => dx,
                1 => dy,
                _ => dz,
            };
            if !draw {
                continue;
            }
            let texture = match model.textures.get(face.texture.strip_prefix('#').unwrap_or(&face.texture)) {
                Some(t) => t.clone(),
                None => ("minecraft:missingno".to_string(), false),
            };
            let uvs = face.uv.unwrap_or_else(|| default_uv(from, to, *dir));
            let uv_lock = (rot.uvlock && turned_model).then(|| uvlock_transform(m, *dir));
            let mut pos = [Vec3::ZERO; 4];
            let mut uv = [[0.0f32; 2]; 4];
            for k in 0..4 {
                let info = FACE_INFO[usize::from(*dir)][k];
                let mut v = Vec3::new(
                    if info[0] { to.x } else { from.x },
                    if info[1] { to.y } else { from.y },
                    if info[2] { to.z } else { from.z },
                ) / 16.0;
                if let Some(r) = e.rotation {
                    v = r.m * (v - r.origin) + r.origin;
                }
                if turned_model {
                    v = m * (v - centre) + centre;
                }
                pos[k] = v;
                let j = (k + usize::from(face.rotation)) % 4;
                let u = if j == 0 || j == 1 { uvs[0] } else { uvs[2] } / 16.0;
                let w = if j == 0 || j == 3 { uvs[1] } else { uvs[3] } / 16.0;
                uv[k] = match uv_lock {
                    Some(t) => {
                        let p = t * Vec3::new(u - 0.5, w - 0.5, 0.0);
                        [p.x + 0.5, p.y + 0.5]
                    }
                    None => [u, w],
                };
            }
            let normal = (pos[1] - pos[0]).cross(pos[2] - pos[0]).normalize_or(Vec3::NAN);
            let facing = nearest(normal);
            if e.rotation.is_none()
                && let Some(f) = facing
            {
                rewind(&mut pos, &mut uv, f);
            }
            let cull = face.cull.map(|c| nearest(m * NORMALS[usize::from(c)]).unwrap_or(c));
            out.push(Quad {
                pos,
                uv,
                dir: facing.unwrap_or(2),
                shade: e.shade,
                cull,
                tint: face.tint,
                texture,
                turned: e.rotation.is_some_and(|r| r.m != Mat3::IDENTITY),
                emission: e.emission,
            });
        }
    }
    out
}

// --------------------------------------------------------------------------
// Blockstates

/// One weighted model of a variant or multipart part.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub model: String,
    pub rot: Rotation,
    pub weight: u32,
}

/// What a blockstate gives one state.
#[derive(Clone, Debug, PartialEq)]
pub enum Selected {
    /// A `variants` entry: one model picked by weight.
    Variants(Vec<Choice>),
    /// The matching `multipart` parts, each picked by weight.
    Multipart(Vec<Vec<Choice>>),
}

impl Selected {
    /// Every model the state can show.
    pub fn choices(&self) -> impl Iterator<Item = &Choice> {
        let (one, many): (&[Choice], &[Vec<Choice>]) = match self {
            Selected::Variants(c) => (c, &[]),
            Selected::Multipart(p) => (&[], p),
        };
        one.iter().chain(many.iter().flatten())
    }
}

/// The models a blockstate file names anywhere.
fn model_ids(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(o) => {
            if let Some(m) = o.get("model").and_then(Value::as_str) {
                out.push(full_id(m));
            }
            o.iter().filter(|(k, _)| *k != "when").for_each(|(_, c)| model_ids(c, out));
        }
        Value::Array(a) => a.iter().for_each(|c| model_ids(c, out)),
        _ => {}
    }
}

fn quadrant(v: Option<&Value>) -> u8 {
    let deg = v.and_then(Value::as_i64).unwrap_or(0).rem_euclid(360);
    (deg / 90) as u8
}

/// Java 26.4.1 `BlockStateModel.Unbaked.ELEMENT_CODEC`: only a list
/// entry has a weight. An omitted weight is one.
fn weight(entry: &Value) -> Option<i32> {
    let Some(w) = entry.get("weight") else { return Some(1) };
    i32::try_from(w.as_u64()?).ok().filter(|&w| w > 0)
}

/// Check a definition once, before expanding it into states and neighbour
/// combinations. Each list is a separate `WeightedRandom.getTotalWeight`
/// and must fit the positive int bound of `BitRandomSource.nextInt`.
fn check_weights(def: &Value) -> Result<(), &'static str> {
    let variants = def.get("variants").and_then(Value::as_object).into_iter().flat_map(|v| v.values());
    let parts = def.get("multipart").and_then(Value::as_array).into_iter().flatten().filter_map(|p| p.get("apply"));
    for list in variants.chain(parts).filter_map(Value::as_array) {
        let mut total = 0i32;
        for entry in list {
            let w = weight(entry).ok_or("variant weight must be a positive int")?;
            total = total.checked_add(w).ok_or("sum of variant weights exceeds 2147483647")?;
        }
        if total == 0 {
            return Err("weighted variant list is empty");
        }
    }
    Ok(())
}

fn choices(v: &Value) -> Vec<Choice> {
    let one = |o: &Value, weight| {
        Some(Choice {
            model: full_id(o.get("model")?.as_str()?),
            rot: Rotation {
                x: quadrant(o.get("x")),
                y: quadrant(o.get("y")),
                z: quadrant(o.get("z")),
                uvlock: o.get("uvlock").and_then(Value::as_bool).unwrap_or(false),
            },
            weight,
        })
    };
    match v {
        Value::Array(a) => a.iter().filter_map(|o| one(o, weight(o)? as u32)).take(MAX_CHOICES).collect(),
        o => one(o, 1).into_iter().collect(),
    }
}

/// A state's Java properties as `name=value` pairs.
pub type Properties = [(&'static str, String)];

/// Whether a variant key (`facing=east,half=lower`) matches `props`. A
/// property the game doesn't keep matches any value.
fn key_matches(key: &str, props: &Properties) -> bool {
    key.split(',').filter(|p| !p.is_empty()).all(|pair| {
        let Some((k, v)) = pair.split_once('=') else { return false };
        props.iter().find(|(name, _)| *name == k).is_none_or(|(_, value)| value == v)
    })
}

/// A multipart `when` (`KeyValueCondition`, `OR`, `AND`). A property the
/// game doesn't keep matches no value (so a fence's arms stay off).
fn when_matches(w: &Value, props: &Properties) -> bool {
    let Some(o) = w.as_object() else { return false };
    if let Some(any) = o.get("OR").and_then(Value::as_array) {
        return any.iter().any(|c| when_matches(c, props));
    }
    if let Some(all) = o.get("AND").and_then(Value::as_array) {
        return all.iter().all(|c| when_matches(c, props));
    }
    o.iter().all(|(k, terms)| {
        let terms = match terms {
            Value::String(s) => s.clone(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => n.to_string(),
            _ => return false,
        };
        let Some((_, value)) = props.iter().find(|(name, _)| name == k) else { return false };
        terms.split('|').any(|t| match t.strip_prefix('!') {
            Some(not) => not != value,
            None => t == value,
        })
    })
}

/// The models a blockstate definition gives a state with `props` (`None`
/// when no variant matches or the definition has invalid weights).
pub fn select(def: &Value, props: &Properties) -> Option<Selected> {
    check_weights(def).ok()?;
    select_checked(def, props)
}

fn select_checked(def: &Value, props: &Properties) -> Option<Selected> {
    if let Some(variants) = def.get("variants").and_then(Value::as_object) {
        let (_, v) = variants.iter().find(|(key, _)| key_matches(key, props))?;
        let c = choices(v);
        return (!c.is_empty()).then_some(Selected::Variants(c));
    }
    let parts = def.get("multipart")?.as_array()?;
    let mut count = 0;
    let picked: Vec<Vec<Choice>> = parts
        .iter()
        .filter(|p| p.get("when").is_none_or(|w| when_matches(w, props)))
        .map(|p| choices(&p["apply"]))
        .filter(|c| !c.is_empty())
        .take_while(|c| {
            count += c.len();
            count <= MAX_CHOICES
        })
        .collect();
    Some(Selected::Multipart(picked))
}

/// Java's own files, with no pack over them.
struct JavaFiles;

impl Files for JavaFiles {
    fn json(&self, namespace: &str, path: &str) -> Option<(Value, bool)> {
        vanilla_json(namespace, path).map(|v| (v, false))
    }

    fn pack_bytes(&self, _: &str, _: &str) -> Option<Vec<u8>> {
        None
    }
}

/// v1.14: the textures Java's own models give a block state, for
/// [`super::textures`] to tell which layer a pack's texture belongs on.
pub(super) struct JavaFaces {
    blockstates: HashMap<&'static str, Option<Value>>,
    resolver: Resolver<'static, JavaFiles>,
}

impl JavaFaces {
    pub fn new() -> Self {
        Self { blockstates: HashMap::new(), resolver: Resolver::new(&JavaFiles) }
    }

    /// The texture (`block/stone`) of the first face each way of the first
    /// model state `b` has, and a bit for each of those with a `tintindex`.
    /// `None` where the state's look is put together from several parts.
    pub fn of(&mut self, b: Block) -> Option<([Option<String>; 6], u8)> {
        let id = crate::commands::blocks::state_java_id(b)?;
        let file = || vanilla_json("minecraft", &format!("blockstates/{id}.json")).filter(|d| check_weights(d).is_ok());
        let def = self.blockstates.entry(id).or_insert_with(file).as_ref()?;
        let Selected::Variants(choices) = select_checked(def, &state::stored(b))? else { return None };
        let choice = choices.first()?;
        let model = self.resolver.resolve(&choice.model)?;
        let turn = choice.rot.matrix();
        let (mut out, mut tinted) = ([const { None }; 6], 0);
        for (dir, face) in model.elements.iter().flat_map(|e| e.iter()).flat_map(|e| &e.faces) {
            let way = usize::from(nearest(turn * NORMALS[usize::from(*dir)]).unwrap_or(*dir));
            if out[way].is_none()
                && let Some(texture) = model.texture(&face.texture)
            {
                out[way] = Some(split_id(texture).1.to_string());
                tinted |= u8::from(face.tint >= 0) << way;
            }
        }
        Some((out, tinted))
    }
}

// --------------------------------------------------------------------------
// Texture layers

/// A texture's draw pass (`ChunkSectionLayer.byTransparency`).
pub const PASS_OPAQUE: u8 = Coverage::Opaque as u8;
pub const PASS_CUTOUT: u8 = Coverage::Cutout as u8;
pub const PASS_TRANSLUCENT: u8 = Coverage::Blend as u8;

/// Where each sprite a model names is drawn from: a game layer (the
/// game's art, or a pack's texture already written into it by
/// [`super::textures`]), or a reserved layer holding a pack's texture.
#[derive(Default)]
pub(super) struct Layers {
    #[cfg(feature = "client")]
    by_key: HashMap<(String, Option<TintKind>), u16>,
    #[cfg(feature = "client")]
    next: u16,
    /// v1.13 Track 8: the layers of the mods' blocks and items by texture
    /// id, which `resource_pack::mods` fills, and those none of them has.
    #[cfg(feature = "client")]
    of_mods: HashMap<&'static str, u16>,
    #[cfg(feature = "client")]
    spare: std::ops::Range<u16>,
    /// The pack textures for the reserved layers.
    #[cfg(feature = "client")]
    images: Vec<super::textures::Override>,
    #[cfg(feature = "client")]
    decoded: HashMap<String, Option<super::textures::Sprite>>,
    /// A binary UV region within an otherwise translucent sprite may
    /// need a second mip chain. Allocate these after ordinary art.
    #[cfg(feature = "client")]
    cutouts: HashMap<u16, (String, Option<TintKind>)>,
    full: usize,
}

/// How a face's texture is prepared for its tint.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum LayerTint {
    /// Drawn as it is.
    None,
    /// Tinted by a biome colour: a pack's grey art is painted in the
    /// kind's reference colour, as the game's tinted art is.
    Biome(TintKind),
    /// Tinted by a fixed colour through the tint palette: a pack's art
    /// always takes its own layer, painted in the grass reference colour
    /// (the game's own art already has the colour).
    Constant,
}

impl LayerTint {
    #[cfg(feature = "client")]
    fn kind(self) -> Option<TintKind> {
        match self {
            LayerTint::None => None,
            LayerTint::Biome(k) => Some(k),
            LayerTint::Constant => Some(TintKind::Grass),
        }
    }
}

impl Layers {
    #[cfg_attr(not(feature = "client"), allow(unused_variables))]
    fn new(mods: bool) -> Layers {
        Layers {
            #[cfg(feature = "client")]
            next: TEX,
            #[cfg(feature = "client")]
            of_mods: crate::mods::content::textures().filter(|_| mods).map(|(layer, id)| (id, layer)).collect(),
            #[cfg(feature = "client")]
            spare: if mods { crate::mods::content::spare_layers() } else { 0..0 },
            ..Default::default()
        }
    }

    /// The next free layer for `sprite`. What isn't Minecraft's goes among
    /// the mods' layers while they are packs, so a mod with many models
    /// leaves the player's packs their own.
    #[cfg(feature = "client")]
    fn reserve(next: &mut u16, spare: &mut std::ops::Range<u16>, sprite: &str) -> Option<u16> {
        if !sprite.starts_with("minecraft:")
            && let Some(layer) = spare.next()
        {
            return Some(layer);
        }
        if *next == MISSING {
            *next = TEX2;
        }
        if *next >= TEX2_END {
            return None;
        }
        let layer = *next;
        *next += 1;
        Some(layer)
    }

    /// Keep the gradient on translucent faces and alpha-test a separate
    /// copy on binary faces. All cutouts of one layer share the copy.
    #[cfg(feature = "client")]
    fn separate_cutouts(&mut self, faces: &mut [BlockFace]) {
        if self.cutouts.is_empty() {
            return;
        }
        let mut variants = HashMap::new();
        for face in faces.iter_mut().filter(|f| f.pass == PASS_CUTOUT) {
            let Some((name, tint)) = self.cutouts.get(&face.layer) else { continue };
            let variant = variants.entry(face.layer).or_insert_with(|| {
                let sprite = self.decoded[name].as_ref()?;
                let layer = Self::reserve(&mut self.next, &mut self.spare, name)?;
                self.images.push(sprite.cutout_layer(layer, *tint));
                Some(layer)
            });
            match *variant {
                Some(layer) => face.layer = layer,
                // Preserve the original art when every slot is spoken for.
                None => face.pass = PASS_TRANSLUCENT,
            }
        }
    }

    /// The game layer that draws Java's texture `name` (`block/stone`).
    pub(super) fn game_layer(name: &str, blocks: bool) -> Option<u16> {
        let targets = super::textures::map().textures.get(name)?;
        // A sprite several items draw (`item/apple`) is the named item's
        // own icon first.
        if !blocks
            && let Some(own) = Self::own_icon(name)
            && targets.targets.contains(&super::textures::Target::Layer(own))
        {
            return Some(own);
        }
        targets.targets.iter().find_map(|t| match t {
            super::textures::Target::Layer(l)
                if !blocks || u32::from(*l) < u32::from(crate::world::block::tex::ITEM_BASE) =>
            {
                Some(*l)
            }
            _ => None,
        })
    }

    /// The icon layer of the item `item/<id>` names.
    fn own_icon(name: &str) -> Option<u16> {
        let id = name.strip_prefix("item/")?;
        let english = crate::java_registry::registry_names()["items"][id].as_str().unwrap_or("");
        crate::java_registry::item(id, english)?.icon_layer()
    }

    /// The layer for `sprite`, prepared for `tint`, the pack image's
    /// transparency where a pack supplies it, and whether the layer holds
    /// the pack's own art. A terrain face supplies the UV region to test
    /// and must get a layer below the item icons.
    #[cfg_attr(not(feature = "client"), allow(unused_variables))]
    fn get<F: Files + ?Sized>(
        &mut self,
        files: &F,
        sprite: &str,
        tint: LayerTint,
        face: Option<&[[f32; 2]; 4]>,
    ) -> (u16, Option<Coverage>, bool) {
        let (ns, path) = split_id(sprite);
        let game = if ns == "minecraft" { Self::game_layer(path, face.is_some()) } else { None };
        #[cfg(feature = "client")]
        {
            // The mods' own layers hold their art as it is.
            let game = game.or_else(|| self.of_mods.get(sprite).copied().filter(|_| tint == LayerTint::None));
            let decoded = self.decoded.entry(sprite.to_string()).or_insert_with(|| {
                let file = format!("textures/{path}.png");
                let bytes = files.pack_bytes(ns, &file)?;
                let img = super::textures::decode_png(&bytes)
                    .inspect_err(|e| log::warn!("Resource pack texture {ns}:{file}: {e}"))
                    .ok()?;
                let metadata = format!("{file}.mcmeta");
                let mcmeta = files.pack_bytes(ns, &metadata);
                // Java 26.4 SpriteResourceLoader rejects a sprite if its
                // metadata is unreadable or its frames do not tile the PNG.
                super::textures::Sprite::new(&img, mcmeta.as_deref(), None)
                    .inspect_err(|e| log::warn!("Resource pack sprite {ns}:{metadata}: {e}"))
                    .ok()
            });
            let Some(decoded) = decoded.as_ref() else {
                return (game.unwrap_or(MISSING), None, false);
            };
            let alpha = decoded.face_coverage(face);
            let mixed = alpha == Coverage::Cutout && decoded.face_coverage(None) == Coverage::Blend;
            // A pack texture with a game layer is written there already
            // (v1.6's overrides), painted for the game's own tint of it; a
            // fixed colour needs the pack's art painted for the palette.
            let named = game.filter(|_| tint != LayerTint::Constant);
            let layer = if let Some(layer) = named {
                layer
            } else {
                let key = (sprite.to_string(), tint.kind());
                if let Some(&layer) = self.by_key.get(&key) {
                    layer
                } else if let Some(layer) = Self::reserve(&mut self.next, &mut self.spare, sprite) {
                    self.by_key.insert(key, layer);
                    self.images.push(decoded.clone().at(layer, String::new(), tint.kind()));
                    layer
                } else {
                    // A constant tint normally gets a private copy. The
                    // named fallback must use its original mip policy.
                    if let Some(layer) = game {
                        return (layer, Some(if mixed { Coverage::Blend } else { alpha }), false);
                    }
                    self.full += 1;
                    return (MISSING, Some(Coverage::Opaque), false);
                }
            };
            if mixed {
                self.cutouts.entry(layer).or_insert_with(|| {
                    let kind = match named {
                        Some(_) => {
                            super::textures::map().textures.get(path).filter(|_| ns == "minecraft").and_then(|t| t.tint)
                        }
                        None => tint.kind(),
                    };
                    (sprite.to_string(), kind)
                });
            }
            (layer, Some(alpha), true)
        }
        #[cfg(not(feature = "client"))]
        {
            (game.unwrap_or(MISSING), None, false)
        }
    }

    /// Distinct images in first-use order for extrusion of generated icons.
    #[cfg(feature = "client")]
    fn frames(&self, sprite: &str) -> Option<&[super::textures::Image]> {
        let decoded = self.decoded.get(sprite)?.as_ref()?;
        Some(match &decoded.animation {
            Some(animation) => &animation.frames,
            None => std::slice::from_ref(&decoded.image),
        })
    }
}

// --------------------------------------------------------------------------
// Blocks for the chunk mesher

/// One face in the terrain's face table (as [`crate::mesh`]'s baked Java
/// faces): vertices in 1/4096 block, UVs in 1/4096 of the texture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockFace {
    pub pos: [[i16; 3]; 4],
    pub uv: [[u16; 2]; 4],
    /// The quad's direction (game face).
    pub dir: u8,
    /// The face its brightness comes from.
    pub shade: u8,
    /// The turned cullface (6 for none).
    pub cull: u8,
    pub layer: u16,
    /// [`FLAG_TURNED`], [`FLAG_NO_AO`], [`FLAG_TINTED`], [`FLAG_FLAME`].
    pub flags: u8,
    /// [`PASS_OPAQUE`], [`PASS_CUTOUT`] or [`PASS_TRANSLUCENT`].
    pub pass: u8,
    /// The element's `light_emission` (0 to 15): the least sky and block
    /// light the face is drawn with (`LightCoordsUtil.lightCoordsWithEmission`).
    pub emission: u8,
    /// The tint its `tintindex` picks from the block's `BlockColors`
    /// sources: 0 none, a [`TintKind`] (1 to 4) for a biome colour, or
    /// [`TINT_CONSTANT`] over `0xRRGGBB` for a fixed one.
    pub tint: u32,
}

/// [`BlockFace::tint`]'s flag for a fixed colour in its low 24 bits.
pub const TINT_CONSTANT: u32 = 1 << 31;

/// Turned by its element's rotation: drawn in the double-sided pass.
pub const FLAG_TURNED: u8 = 1;
/// Its model has `ambientocclusion: false` (the mesher lights a block by
/// its first part's model, [`BakedChoice::ao`], as Java does).
pub const FLAG_NO_AO: u8 = 2;
/// Its `tintindex` names a tint source of the block ([`BlockFace::tint`]).
pub const FLAG_TINTED: u8 = 4;
/// Flame sprites stay luminous and cast no terrain shadow even when a
/// tint or a cutout mip chain puts the sampled pixels on a private layer.
pub const FLAG_FLAME: u8 = 8;
/// In the first vertex's third word, above the 16-bit V and 3-bit shade
/// direction. The shader and CPU shadow cache read the same face table.
pub const GPU_FLAME: u32 = 1 << 19;

/// The scale of [`BlockFace`]'s positions and UVs.
pub const UNIT: f32 = 4096.0;

impl BlockFace {
    /// A vertex in blocks.
    pub fn vertex(&self, k: usize) -> Vec3 {
        Vec3::from_array(self.pos[k].map(|c| f32::from(c) / UNIT))
    }

    /// Whether it lies flat on the cell's edge it points to.
    pub fn on_edge(&self) -> bool {
        let d = usize::from(self.dir / 2);
        let edge = if self.dir.is_multiple_of(2) { UNIT as i16 } else { 0 };
        self.flags & FLAG_TURNED == 0 && self.pos.iter().all(|p| p[d] == edge)
    }
}

/// A weighted model of one part: its faces' range in [`Blocks::faces`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BakedChoice {
    pub weight: u32,
    pub start: u32,
    pub len: u32,
    /// The model's `ambientocclusion` (`BlockStateModelPart.useAmbientOcclusion`).
    pub ao: bool,
}

/// One part of a state's model (a variant list, or a multipart part).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Part {
    pub total: u32,
    pub choices: Vec<BakedChoice>,
}

/// A taken-over state's model.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct StateModel {
    pub multipart: bool,
    pub parts: Vec<Part>,
}

impl StateModel {
    /// The face ranges drawn at world position `pos`: Java's random pick
    /// of each part (`WeightedVariants`, and `MultiPartModel`'s reseeded
    /// random per part), each with whether the block is lit with ambient
    /// occlusion: the first part's model says
    /// (`ModelBlockRenderer.tesselateBlock`: `parts.getFirst().useAmbientOcclusion()`).
    pub fn pick(&self, pos: [i32; 3], mut each: impl FnMut(std::ops::Range<usize>, bool)) {
        let [x, y, z] = pos;
        fn pick(part: &Part, seed: i64) -> Option<&BakedChoice> {
            if part.choices.len() == 1 {
                return part.choices.first();
            }
            let mut n = crate::mesh::variants::next_int_seeded(seed, part.total) as i64;
            part.choices.iter().find(|c| {
                n -= i64::from(c.weight);
                n < 0
            })
        }
        let seed = if self.multipart {
            crate::mesh::variants::multipart_seed(x, y, z)
        } else {
            crate::world::offset::block_seed(x, y, z)
        };
        let mut ao = None;
        for part in &self.parts {
            if let Some(c) = pick(part, seed) {
                let ao = *ao.get_or_insert(c.ao);
                each(c.start as usize..(c.start + c.len) as usize, ao);
            }
        }
    }
}

/// [`Blocks::state`]'s flag for a model derived from neighbours or motion.
pub const STATE_DERIVED: u32 = 1 << 31;

/// Every taken-over block state's baked model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Blocks {
    /// Per state id: 0 for the game's own drawing, else 1 + its index in
    /// [`Blocks::models`], or for a state with computed properties
    /// [`STATE_DERIVED`], its [`Derived`] kind in bits 24 to
    /// 30 and where its combinations start in [`Blocks::derived`].
    pub state: Vec<u32>,
    /// Per combination of a state's derived
    /// properties ([`Derived::combo`]): 1 + its model's index in
    /// [`Blocks::models`], or 0 where the blockstate gives it no model.
    pub derived: Vec<u32>,
    pub models: Vec<StateModel>,
    pub faces: Vec<BlockFace>,
    /// The Java ids of the blocks taken over.
    pub ids: Vec<String>,
}

impl Blocks {
    /// The model drawn for state `b`, if a pack took it over and it
    /// doesn't depend on the block's neighbours or motion.
    #[inline]
    pub fn model(&self, b: Block) -> Option<&StateModel> {
        match self.state.get(usize::from(b.0)) {
            Some(&i) if i != 0 && i & STATE_DERIVED == 0 => self.models.get(i as usize - 1),
            _ => None,
        }
    }

    /// The model drawn for state `b` among the neighbours `at` gives
    /// (offsets from its cell), if a pack took it over: a fence's with the
    /// arms it joins, a wall's with its sides.
    #[inline]
    pub fn model_at(&self, b: Block, at: &dyn Fn(glam::IVec3) -> Block) -> Option<&StateModel> {
        let i = *self.state.get(usize::from(b.0))?;
        if i & STATE_DERIVED == 0 {
            return self.models.get((i as usize).checked_sub(1)?);
        }
        let kind = Derived::ALL[(i >> 24 & 0x7F) as usize];
        let combo = kind.combo(b, at);
        let m = *self.derived.get((i & 0xFF_FFFF) as usize + combo)?;
        self.models.get((m as usize).checked_sub(1)?)
    }

    /// A moving block stands alone. Only a sliding piston head takes
    /// a different model according to its progress.
    fn loose_model(&self, b: Block, short_head: bool) -> Option<&StateModel> {
        if short_head && Derived::of(b) == Some(Derived::PistonHead) {
            self.model_combo(b, 1)
        } else {
            self.model_at(b, &|_| Block::AIR)
        }
    }

    /// The model of state `b` with the derived properties of
    /// combination `combo` (a taken-over fence with given arms).
    pub fn model_combo(&self, b: Block, combo: usize) -> Option<&StateModel> {
        let i = *self.state.get(usize::from(b.0))?;
        if i & STATE_DERIVED == 0 {
            return self.models.get((i as usize).checked_sub(1)?);
        }
        let m = *self.derived.get((i & 0xFF_FFFF) as usize + combo)?;
        self.models.get((m as usize).checked_sub(1)?)
    }

    /// The u32 words the terrain shader reads the faces from, as
    /// [`crate::mesh::java_face_words`] lays out the game's own.
    pub fn gpu_words(&self) -> Vec<u32> {
        let mut out = Vec::with_capacity(self.faces.len() * 12);
        for f in &self.faces {
            let mut metadata = u32::from(f.shade) << 16;
            if f.flags & FLAG_FLAME != 0 {
                metadata |= GPU_FLAME;
            }
            for k in 0..4 {
                let [x, y, z] = f.pos[k].map(|c| u32::from(c as u16));
                let [u, v] = f.uv[k].map(u32::from);
                out.push(x | y << 16);
                out.push(z | u << 16);
                out.push(v | if k == 0 { metadata } else { 0 });
            }
        }
        out
    }
}

/// The draw pass of a face of `b` with a texture of `alpha` (a pack's
/// image) or the game's art (`None`): Java's layer by the sprite's alpha,
/// else the block's own.
fn pass_of(b: Block, alpha: Option<Coverage>, force_translucent: bool) -> u8 {
    if force_translucent { PASS_TRANSLUCENT } else { alpha.unwrap_or_else(|| Coverage::block(b)) as u8 }
}

fn to_unit(v: f32) -> i16 {
    (v * UNIT).round().clamp(i16::MIN as f32, i16::MAX as f32) as i16
}

/// Whether the mesher can take state `b` over: the game draws it in the
/// chunk mesh (not air, a plain fluid, or a block drawn only as an entity).
fn meshable(b: Block) -> bool {
    b != Block::AIR
        && !matches!(b.kind(), RenderKind::Invisible | RenderKind::Undrawn)
        && !(b.fluid().is_some() && !b.is_waterlogged())
}

/// A baked model's key: model id, rotation, the block's tint sources and
/// block kind.
type ModelKey = (String, Rotation, Vec<TintSource>, u16);

#[derive(Default)]
struct BlockBaker {
    blocks: Blocks,
    by_model: HashMap<ModelKey, Option<(u32, u32, bool)>>,
    by_state_model: HashMap<StateModel, u32>,
    overflow: usize,
}

impl BlockBaker {
    /// Bakes what a blockstate gives state `b`: 1 + the model's index in
    /// [`Blocks::models`].
    fn state_model<F: Files + ?Sized>(
        &mut self,
        resolver: &mut Resolver<F>,
        layers: &mut Layers,
        files: &F,
        b: Block,
        sources: &[TintSource],
        selected: Selected,
    ) -> u32 {
        let (multipart, lists) = match selected {
            Selected::Variants(c) => (false, vec![c]),
            Selected::Multipart(p) => (true, p),
        };
        let mut parts = Vec::new();
        for list in &lists {
            // `check_weights` bounded the entire list, including any
            // entries omitted by MAX_CHOICES.
            let total = list.iter().map(|c| c.weight).sum();
            let mut part = Part { total, choices: Vec::with_capacity(list.len()) };
            for c in list {
                let (start, len, ao) = self.bake(resolver, layers, files, b, sources, c).unwrap_or((0, 0, true));
                part.choices.push(BakedChoice { weight: c.weight, start, len, ao });
            }
            parts.push(part);
        }
        let model = StateModel { multipart, parts };
        if let Some(&i) = self.by_state_model.get(&model) {
            return i;
        }
        self.blocks.models.push(model.clone());
        let i = self.blocks.models.len() as u32;
        self.by_state_model.insert(model, i);
        i
    }

    /// Bakes `choice` for state `b` (its faces' range and the model's
    /// `ambientocclusion`).
    fn bake<F: Files + ?Sized>(
        &mut self,
        resolver: &mut Resolver<F>,
        layers: &mut Layers,
        files: &F,
        b: Block,
        sources: &[TintSource],
        choice: &Choice,
    ) -> Option<(u32, u32, bool)> {
        let key = (choice.model.clone(), choice.rot, sources.to_vec(), b.kind() as u16);
        if let Some(r) = self.by_model.get(&key) {
            return *r;
        }
        // Nothing more fits, so nothing more is worked out.
        if self.blocks.faces.len() >= MAX_FACES {
            self.overflow += 1;
            return None;
        }
        let r = resolver.resolve(&choice.model).map(|model| {
            let start = self.blocks.faces.len() as u32;
            let no_ao = !model.ambient_occlusion;
            for q in bake(&model, choice.rot) {
                if self.blocks.faces.len() >= MAX_FACES {
                    self.overflow += 1;
                    break;
                }
                // `ModelBlockRenderer.computeTintColor`: the index picks one
                // of the block's sources; past the list, white.
                let source = usize::try_from(q.tint).ok().and_then(|i| sources.get(i)).copied();
                let (layer, alpha, tint) = match source {
                    None | Some(TintSource::Blank) => {
                        let (layer, alpha, _) = layers.get(files, &q.texture.0, LayerTint::None, Some(&q.uv));
                        (layer, alpha, 0)
                    }
                    Some(TintSource::Biome(kind)) => {
                        let (layer, alpha, _) = layers.get(files, &q.texture.0, LayerTint::Biome(kind), Some(&q.uv));
                        (layer, alpha, kind as u32)
                    }
                    // The game's own art is painted in the fixed colour.
                    Some(TintSource::Constant(rgb)) => {
                        let (layer, alpha, own) = layers.get(files, &q.texture.0, LayerTint::Constant, Some(&q.uv));
                        (layer, alpha, if own { TINT_CONSTANT | rgb & 0xFF_FFFF } else { 0 })
                    }
                };
                let tinted = tint != 0;
                let flame = layer != MISSING
                    && matches!(
                        split_id(&q.texture.0),
                        ("minecraft", "block/fire_0" | "block/fire_1" | "block/soul_fire_0" | "block/soul_fire_1")
                    );
                let flags = (u8::from(q.turned) * FLAG_TURNED)
                    | (u8::from(no_ao) * FLAG_NO_AO)
                    | (u8::from(tinted) * FLAG_TINTED)
                    | (u8::from(flame) * FLAG_FLAME);
                self.blocks.faces.push(BlockFace {
                    pos: q.pos.map(|p| p.to_array().map(to_unit)),
                    uv: q.uv.map(|t| t.map(|c| (c.clamp(0.0, 1.0) * UNIT).round() as u16)),
                    dir: q.dir,
                    shade: q.shade.unwrap_or(q.dir),
                    cull: q.cull.unwrap_or(6),
                    layer,
                    flags,
                    pass: pass_of(b, alpha, q.texture.1),
                    emission: q.emission,
                    tint,
                });
            }
            (start, self.blocks.faces.len() as u32 - start, model.ambient_occlusion)
        });
        self.by_model.insert(key, r);
        r
    }
}

// --------------------------------------------------------------------------
// Everything a pack set gives

/// The selected packs' models, baked.
#[derive(Default)]
pub struct Baked {
    pub blocks: Blocks,
    pub items: Items,
    /// Pack textures for the reserved layers.
    #[cfg(feature = "client")]
    pub textures: Vec<super::textures::Override>,
    /// Problems met (broken files, missing parents, a full face table or
    /// layer range), for the log.
    pub warnings: Vec<String>,
}

impl Baked {
    /// Whether nothing is taken over.
    pub fn is_empty(&self) -> bool {
        self.blocks.ids.is_empty() && self.items.is_empty()
    }
}

/// Bakes what `files` (the selected packs over Java's own) change. Without
/// any pack, nothing.
pub fn load(stack: &Stack) -> Baked {
    if !stack.has_models() {
        return Baked::default();
    }
    bake_all(stack)
}

/// [`load`] over any [`Files`].
pub fn bake_all<F: Files + ?Sized>(files: &F) -> Baked {
    let mut resolver = Resolver::new(files);
    let mut layers = Layers::new(files.has_mods());
    let mut blocks = BlockBaker::default();
    // v1.13 Track 8: what a mod's block shows by default, for its item.
    let mut shown: HashMap<&'static str, String> = HashMap::new();
    crate::mods::content::seal();
    blocks.blocks.state = vec![0; STATE_CAPACITY];
    let mut defs: HashMap<&'static str, Option<(Arc<Value>, bool)>> = HashMap::new();
    let mut taken: std::collections::BTreeSet<&'static str> = Default::default();
    // Whether any model a blockstate file names comes from a pack (for the
    // states whose models depend on their neighbours or motion).
    let mut names_pack_model: HashMap<&'static str, bool> = HashMap::new();
    for state in 1..STATE_CAPACITY as u16 {
        let b = Block(state);
        if !meshable(b) {
            continue;
        }
        let id = crate::commands::blocks::java_id(b);
        if id == "air" {
            continue;
        }
        let Some((def, def_from_pack)) = defs
            .entry(id)
            .or_insert_with(|| {
                let (ns, path) = split_id(id);
                let file = format!("blockstates/{path}.json");
                let (def, from_pack) = files.json(ns, &file)?;
                if let Err(reason) = check_weights(&def) {
                    resolver.warnings.push(format!("{ns}:{file}: {reason}"));
                    return None;
                }
                Some((Arc::new(def), from_pack))
            })
            .clone()
        else {
            continue;
        };
        let mut props = state::stored(b);
        let sources = state::tint_sources(id, b);
        let Some(kind) = Derived::of(b) else {
            let Some(selected) = select_checked(&def, &props) else { continue };
            let from_pack =
                def_from_pack || selected.choices().any(|c| resolver.resolve(&c.model).is_some_and(|m| m.from_pack));
            if !from_pack {
                continue;
            }
            if let Some(ty) = crate::mods::content::block_type(b)
                && ty.default_state() == b
                && let Some(first) = selected.choices().next()
            {
                shown.insert(id, first.model.clone());
            }
            let index = blocks.state_model(&mut resolver, &mut layers, files, b, &sources, selected);
            blocks.blocks.state[usize::from(state)] = index;
            taken.insert(id);
            continue;
        };
        // One model per combination of properties derived from neighbours
        // or from motion (a piston head's short arm).
        let from_pack = def_from_pack
            || *names_pack_model.entry(id).or_insert_with(|| {
                let mut models = Vec::new();
                model_ids(&def, &mut models);
                models.iter().any(|m| resolver.resolve(m).is_some_and(|m| m.from_pack))
            });
        if !from_pack || blocks.blocks.derived.len() + kind.combos() > 0xFF_FFFF {
            continue;
        }
        let base = blocks.blocks.derived.len() as u32;
        let stored = props.len();
        for combo in 0..kind.combos() {
            props.truncate(stored);
            kind.props(combo, &mut props);
            let index = match select_checked(&def, &props) {
                Some(selected) => blocks.state_model(&mut resolver, &mut layers, files, b, &sources, selected),
                None => 0,
            };
            blocks.blocks.derived.push(index);
        }
        blocks.blocks.state[usize::from(state)] = STATE_DERIVED | (kind as u32) << 24 | base;
        taken.insert(id);
    }
    blocks.blocks.ids = taken.into_iter().map(str::to_string).collect();
    if blocks.blocks.ids.is_empty() {
        blocks.blocks.state.clear();
    }

    let mut item_warnings = Vec::new();
    let items = items::bake_items(files, &mut resolver, &mut layers, &shown, &mut item_warnings);
    #[cfg(feature = "client")]
    layers.separate_cutouts(&mut blocks.blocks.faces);

    let mut warnings = std::mem::take(&mut resolver.warnings);
    warnings.append(&mut item_warnings);
    if blocks.overflow > 0 {
        warnings.push(format!("{} block model faces past the face table were left out", blocks.overflow));
    }
    if layers.full > 0 {
        warnings.push(format!("{} pack textures past the reserved layers show the missing texture", layers.full));
    }
    Baked {
        blocks: blocks.blocks,
        items,
        #[cfg(feature = "client")]
        textures: layers.images,
        warnings,
    }
}

// --------------------------------------------------------------------------
// The models in use

/// v1.8 Track 3: a block of the world drawn outside the chunk meshes (a
/// falling block, a block a piston moves, primed TNT): what Java's
/// `MovingBlockRenderState` holds of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loose {
    /// `randomSeedPos`: the cell its random variant is picked for.
    pub seed: [i32; 3],
    /// The biome colours where it is, by [`TintKind::index`].
    pub biome: [u32; 4],
    /// `PistonHeadBlock.SHORT` on a sliding head, false on other blocks.
    pub short_head: bool,
}

/// The quads of a pack's model of state `b` drawn loose, or `None` where
/// the game draws the state itself. Java draws falling and moving blocks
/// with `ModelBlockRenderer` over a level that holds only the block
/// (`MovingBlockRenderState.getBlockState` is air everywhere else), so a
/// neighbour-shaped block is drawn here as it stands alone. A tinted face
/// is drawn in its colour over the colour its layer is painted in (the
/// block model pass multiplies; see [`LayerTint`]).
pub fn loose_quads(b: Block, loose: &Loose) -> Option<Vec<crate::world::colour_blocks::banner::Quad>> {
    let mut out = Vec::new();
    visit_loose_quads(b, loose, |q, _| out.push(q))?;
    Some(out)
}

/// As [`loose_quads`], with the baked shade direction of each face.
/// A pack may override that direction independently of the geometry.
pub fn visit_loose_quads(
    b: Block,
    loose: &Loose,
    mut visit: impl FnMut(crate::world::colour_blocks::banner::Quad, usize),
) -> Option<()> {
    let pack = installed()?;
    let model = pack.blocks.loose_model(b, loose.short_head)?;
    let over = |colour: u32, painted: u32| {
        let c = |shift: u32| {
            let (a, b) = ((colour >> shift & 0xFF) as f32, (painted >> shift & 0xFF).max(1) as f32);
            (a / b * 255.0).round().min(255.0) as u8
        };
        [c(16), c(8), c(0), 255]
    };
    model.pick(loose.seed, |range, _| {
        for f in &pack.blocks.faces[range] {
            let corners = [0, 1, 2, 3].map(|k| f.vertex(k));
            let tint = match f.tint {
                0 => None,
                t if t & TINT_CONSTANT != 0 => Some(over(t & 0xFF_FFFF, TintKind::Grass.reference())),
                t => TintKind::ALL.get(t as usize - 1).map(|k| over(loose.biome[k.index()], k.reference())),
            };
            visit(
                crate::world::colour_blocks::banner::Quad {
                    corners,
                    uv: f.uv.map(|t| t.map(|c| f32::from(c) / UNIT)),
                    layer: f.layer,
                    normal: (corners[1] - corners[0]).cross(corners[2] - corners[0]).normalize_or_zero(),
                    tint,
                },
                usize::from(f.shade),
            );
        }
    });
    Some(())
}

static INSTALLED: RwLock<Option<Arc<Baked>>> = RwLock::new(None);

/// Makes `baked` the models drawn from now on (`None`, or an empty set:
/// the game's own).
pub fn install(baked: Option<Arc<Baked>>) {
    let baked = baked.filter(|b| !b.is_empty());
    items::set_active(baked.as_ref().is_some_and(|b| !b.items.is_empty()));
    *INSTALLED.write().unwrap_or_else(|e| e.into_inner()) = baked;
}

/// The models in use, if a pack took anything over.
pub fn installed() -> Option<Arc<Baked>> {
    INSTALLED.read().unwrap_or_else(|e| e.into_inner()).clone()
}

#[cfg(test)]
mod round2_tests;
#[cfg(test)]
pub(crate) mod tests;
