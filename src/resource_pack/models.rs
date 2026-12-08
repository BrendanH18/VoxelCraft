//! v1.7 Track 3 (DEF-05, the resource half): a resource pack's block and
//! item models, as Java 26.3 reads and bakes them.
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
//!   and `z` (with `uvlock`), once per distinct (model, rotation): the chunk
//!   mesher draws a taken-over state's precomputed faces ([`Blocks`]) and
//!   nothing of the game's own shape, and every other state as before;
//! - **items**: every item's `items/<id>.json` definition (`minecraft:model`,
//!   `condition`, `select`, `range_dispatch`, `composite`, `empty`) is
//!   parsed into a tree whose leaves are baked models ([`Items`]): a model
//!   with elements is a 3D mesh with its display transforms
//!   ([`crate::content::item_models::Mesh`]), an `item/generated` one its
//!   `layer0` sprite. Again only where a pack supplies the definition or a
//!   model in a leaf's chain;
//! - **textures** a model names that the game has no layer for (a pack's
//!   own textures) get the reserved layers [`TEX`]..[`TEX_END`] (v1.7
//!   reservations), written by the renderer with the other pack textures.
//!
//! What the game's renderer can't take is left out and listed in the
//! track's verification record (entity-drawn blocks, models with more
//! faces than the face table holds, tints past index 0, and so on).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};

use glam::{Mat3, Vec3};
use serde_json::Value;

use super::stack::{Found, Stack};
use crate::world::biome_tint::{BlockTint, TintKind, block_tint};
use crate::world::block::{Block, RenderKind, STATE_CAPACITY};

/// The first texture layer of the v1.7 Track 3 reservation (5072..5199).
pub const TEX: u16 = 5072;
/// One past the reservation's last layer.
pub const TEX_END: u16 = 5200;
/// The reservation's last layer is never written: it keeps the game's
/// missing-texture art, for a texture neither a pack nor the game has.
pub const MISSING: u16 = TEX_END - 1;

/// Faces the terrain shader's table can name past the game's own (a quad's
/// face index has 18 bits).
pub const MAX_FACES: usize = (1 << 18) - 8192;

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
            Some(Value::Array(a)) => Some(Arc::new(a.iter().map(parse_element).collect::<Result<Vec<_>, _>>()?)),
            Some(_) => return Err("elements must be a list".into()),
            None => None,
        };
        let display = v
            .get("display")
            .and_then(Value::as_object)
            .map(|d| d.iter().map(|(k, t)| (k.clone(), parse_transform(t))).collect())
            .unwrap_or_default();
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

/// Reads and resolves models, each file once.
pub struct Resolver<'a, F: Files + ?Sized> {
    files: &'a F,
    models: HashMap<String, Option<Arc<Model>>>,
    resolved: HashMap<String, Option<Arc<Resolved>>>,
    /// Problems met, for the log.
    pub warnings: Vec<String>,
}

impl<'a, F: Files + ?Sized> Resolver<'a, F> {
    pub fn new(files: &'a F) -> Self {
        Resolver { files, models: HashMap::new(), resolved: HashMap::new(), warnings: Vec::new() }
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
        loop {
            let mut changed = false;
            refs.retain(|slot, target| match values.get(target).cloned() {
                Some(v) => {
                    values.insert(slot.clone(), v);
                    changed = true;
                    false
                }
                None => true,
            });
            if !changed {
                break;
            }
        }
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

fn quadrant(v: Option<&Value>) -> u8 {
    let deg = v.and_then(Value::as_i64).unwrap_or(0).rem_euclid(360);
    (deg / 90) as u8
}

fn choices(v: &Value) -> Vec<Choice> {
    let one = |o: &Value| {
        Some(Choice {
            model: full_id(o.get("model")?.as_str()?),
            rot: Rotation {
                x: quadrant(o.get("x")),
                y: quadrant(o.get("y")),
                z: quadrant(o.get("z")),
                uvlock: o.get("uvlock").and_then(Value::as_bool).unwrap_or(false),
            },
            weight: o.get("weight").and_then(Value::as_u64).unwrap_or(1).max(1) as u32,
        })
    };
    match v {
        Value::Array(a) => a.iter().filter_map(one).collect(),
        o => one(o).into_iter().collect(),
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
/// when no variant matches).
pub fn select(def: &Value, props: &Properties) -> Option<Selected> {
    if let Some(variants) = def.get("variants").and_then(Value::as_object) {
        let (_, v) = variants.iter().find(|(key, _)| key_matches(key, props))?;
        let c = choices(v);
        return (!c.is_empty()).then_some(Selected::Variants(c));
    }
    let parts = def.get("multipart")?.as_array()?;
    let picked: Vec<Vec<Choice>> = parts
        .iter()
        .filter(|p| p.get("when").is_none_or(|w| when_matches(w, props)))
        .map(|p| choices(&p["apply"]))
        .filter(|c| !c.is_empty())
        .collect();
    Some(Selected::Multipart(picked))
}

// --------------------------------------------------------------------------
// Texture layers

/// A texture's draw pass (`ChunkSectionLayer.byTransparency`).
pub const PASS_OPAQUE: u8 = 0;
pub const PASS_CUTOUT: u8 = 1;
pub const PASS_TRANSLUCENT: u8 = 2;

/// Where each sprite a model names is drawn from: a game layer (the
/// game's art, or a pack's texture already written into it by
/// [`super::textures`]), or a reserved layer holding a pack's texture.
#[derive(Default)]
struct Layers {
    #[cfg(feature = "client")]
    by_key: HashMap<(String, Option<TintKind>), (u16, Option<Transparency>)>,
    #[cfg(feature = "client")]
    next: u16,
    /// The pack textures for the reserved layers.
    #[cfg(feature = "client")]
    images: Vec<super::textures::Override>,
    #[cfg(feature = "client")]
    decoded: HashMap<String, Option<(String, super::textures::Image)>>,
    full: usize,
}

/// A sprite's alpha over a face's UV rectangle (`computeTransparency`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Transparency {
    transparent: bool,
    translucent: bool,
}

impl Layers {
    fn new() -> Layers {
        Layers {
            #[cfg(feature = "client")]
            next: TEX,
            ..Default::default()
        }
    }

    /// The game layer that draws Java's texture `name` (`block/stone`).
    fn game_layer(name: &str, blocks: bool) -> Option<u16> {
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

    /// The layer for `sprite`, tinted for a block tinted by `tint`, and the
    /// pack image's transparency where a pack supplies it. `blocks` asks for
    /// a layer the terrain can address (below the item icons).
    #[cfg_attr(not(feature = "client"), allow(unused_variables))]
    fn get<F: Files + ?Sized>(
        &mut self,
        files: &F,
        sprite: &str,
        tint: Option<TintKind>,
        blocks: bool,
    ) -> (u16, Option<Transparency>) {
        let (ns, path) = split_id(sprite);
        let game = if ns == "minecraft" { Self::game_layer(path, blocks) } else { None };
        #[cfg(feature = "client")]
        {
            let decoded = self.decoded.entry(sprite.to_string()).or_insert_with(|| {
                let file = format!("textures/{path}.png");
                let bytes = files.pack_bytes(ns, &file)?;
                match super::textures::decode_png(&bytes) {
                    Ok(img) => {
                        let mcmeta = files.pack_bytes(ns, &format!("{file}.mcmeta"));
                        // v1.8 Track 4: 16 x 16, or 32 x 32 for larger art.
                        Some((sprite.to_string(), img.first_frame(mcmeta.as_deref()).layer_sized()))
                    }
                    Err(e) => {
                        log::warn!("Resource pack texture {ns}:{file}: {e}");
                        None
                    }
                }
            });
            let Some((_, image)) = decoded.clone() else {
                return (game.unwrap_or(MISSING), None);
            };
            let alpha = Some(image_transparency(&image));
            // A pack texture with a game layer is written there already.
            if let Some(l) = game {
                return (l, alpha);
            }
            let key = (sprite.to_string(), tint);
            if let Some(&(l, _)) = self.by_key.get(&key) {
                return (l, alpha);
            }
            if self.next >= MISSING {
                self.full += 1;
                return (MISSING, alpha);
            }
            let layer = self.next;
            self.next += 1;
            self.by_key.insert(key, (layer, alpha));
            let image = match tint {
                Some(kind) => image.tinted(kind),
                None => image,
            };
            self.images.push(super::textures::Override {
                target: super::textures::Target::Layer(layer),
                pack: String::new(),
                image,
                // Pack-only model textures show their first frame (v1.7
                // Track 3); Track 4's animations play on game layers.
                animation: None,
            });
            (layer, alpha)
        }
        #[cfg(not(feature = "client"))]
        {
            (game.unwrap_or(MISSING), None)
        }
    }
}

#[cfg(feature = "client")]
fn image_transparency(img: &super::textures::Image) -> Transparency {
    let mut t = Transparency::default();
    for p in &img.px {
        match p[3] {
            0 => t.transparent = true,
            255 => {}
            _ => t.translucent = true,
        }
    }
    t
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
    /// [`FLAG_TURNED`], [`FLAG_NO_AO`], [`FLAG_TINTED`].
    pub flags: u8,
    /// [`PASS_OPAQUE`], [`PASS_CUTOUT`] or [`PASS_TRANSLUCENT`].
    pub pass: u8,
}

/// Turned by its element's rotation: drawn in the double-sided pass.
pub const FLAG_TURNED: u8 = 1;
/// Its model has `ambientocclusion: false`.
pub const FLAG_NO_AO: u8 = 2;
/// It has a `tintindex` (the block's biome colour).
pub const FLAG_TINTED: u8 = 4;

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
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BakedChoice {
    pub weight: u32,
    pub start: u32,
    pub len: u32,
}

/// One part of a state's model (a variant list, or a multipart part).
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub total: u32,
    pub choices: Vec<BakedChoice>,
}

/// A taken-over state's model.
#[derive(Clone, Debug, PartialEq)]
pub struct StateModel {
    pub multipart: bool,
    pub parts: Vec<Part>,
}

impl StateModel {
    /// The face ranges drawn at world position `pos`: Java's random pick
    /// of each part (`WeightedVariants`, and `MultiPartModel`'s reseeded
    /// random per part).
    pub fn pick(&self, pos: [i32; 3], mut each: impl FnMut(std::ops::Range<usize>)) {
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
            crate::mesh::variants::java_seed(x, y, z)
        };
        for part in &self.parts {
            if let Some(c) = pick(part, seed) {
                each(c.start as usize..(c.start + c.len) as usize);
            }
        }
    }
}

/// Every taken-over block state's baked model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Blocks {
    /// Per state id: 0 for the game's own drawing, else 1 + its index in
    /// [`Blocks::models`].
    pub state: Vec<u32>,
    pub models: Vec<StateModel>,
    pub faces: Vec<BlockFace>,
    /// The Java ids of the blocks taken over.
    pub ids: Vec<String>,
}

impl Blocks {
    /// The model drawn for state `b`, if a pack took it over.
    #[inline]
    pub fn model(&self, b: Block) -> Option<&StateModel> {
        match self.state.get(usize::from(b.0)) {
            Some(&i) if i != 0 => self.models.get(i as usize - 1),
            _ => None,
        }
    }

    /// The u32 words the terrain shader reads the faces from, as
    /// [`crate::mesh::java_face_words`] lays out the game's own.
    pub fn gpu_words(&self) -> Vec<u32> {
        let mut out = Vec::with_capacity(self.faces.len() * 12);
        for f in &self.faces {
            for k in 0..4 {
                let [x, y, z] = f.pos[k].map(|c| u32::from(c as u16));
                let [u, v] = f.uv[k].map(u32::from);
                out.push(x | y << 16);
                out.push(z | u << 16);
                out.push(v | if k == 0 { u32::from(f.shade) << 16 } else { 0 });
            }
        }
        out
    }
}

/// The tint kind a state's tinted faces take.
fn tint_kind(b: Block) -> Option<TintKind> {
    match block_tint(b) {
        BlockTint::Kind(k) => Some(k),
        BlockTint::WaterLayer => Some(TintKind::Water),
        BlockTint::None => None,
    }
}

/// The draw pass of a face of `b` with a texture of `alpha` (a pack's
/// image) or the game's art (`None`): Java's layer by the sprite's alpha,
/// else the block's own.
fn pass_of(b: Block, alpha: Option<Transparency>, force_translucent: bool) -> u8 {
    if force_translucent {
        return PASS_TRANSLUCENT;
    }
    match alpha {
        Some(t) if t.translucent => PASS_TRANSLUCENT,
        Some(t) if t.transparent => PASS_CUTOUT,
        Some(_) => PASS_OPAQUE,
        None => match b.kind() {
            RenderKind::Translucent => PASS_TRANSLUCENT,
            RenderKind::Opaque => PASS_OPAQUE,
            _ => PASS_CUTOUT,
        },
    }
}

fn to_unit(v: f32) -> i16 {
    (v * UNIT).round().clamp(i16::MIN as f32, i16::MAX as f32) as i16
}

/// Whether the mesher can take state `b` over: the game draws it in the
/// chunk mesh (not air, a plain fluid, or a block drawn only as an entity).
fn meshable(b: Block) -> bool {
    b != Block::AIR && b.kind() != RenderKind::Invisible && !(b.fluid().is_some() && !b.is_waterlogged())
}

/// A baked model's key: model id, rotation, tint source and block kind.
type ModelKey = (String, Rotation, Option<TintKind>, u16);

#[derive(Default)]
struct BlockBaker {
    blocks: Blocks,
    by_model: HashMap<ModelKey, Option<(u32, u32)>>,
    overflow: usize,
}

impl BlockBaker {
    /// Bakes `choice` for state `b` (its faces' range).
    fn bake<F: Files + ?Sized>(
        &mut self,
        resolver: &mut Resolver<F>,
        layers: &mut Layers,
        files: &F,
        b: Block,
        choice: &Choice,
    ) -> Option<(u32, u32)> {
        let tint = tint_kind(b);
        let key = (choice.model.clone(), choice.rot, tint, b.kind() as u16);
        if let Some(r) = self.by_model.get(&key) {
            return *r;
        }
        let r = resolver.resolve(&choice.model).map(|model| {
            let start = self.blocks.faces.len() as u32;
            let no_ao = !model.ambient_occlusion;
            for q in bake(&model, choice.rot) {
                if self.blocks.faces.len() >= MAX_FACES {
                    self.overflow += 1;
                    break;
                }
                let tinted = q.tint >= 0 && tint.is_some();
                let (layer, alpha) = layers.get(files, &q.texture.0, if tinted { tint } else { None }, true);
                let flags = (u8::from(q.turned) * FLAG_TURNED)
                    | (u8::from(no_ao) * FLAG_NO_AO)
                    | (u8::from(tinted) * FLAG_TINTED);
                self.blocks.faces.push(BlockFace {
                    pos: q.pos.map(|p| p.to_array().map(to_unit)),
                    uv: q.uv.map(|t| t.map(|c| (c.clamp(0.0, 1.0) * UNIT).round() as u16)),
                    dir: q.dir,
                    shade: q.shade.unwrap_or(q.dir),
                    cull: q.cull.unwrap_or(6),
                    layer,
                    flags,
                    pass: pass_of(b, alpha, q.texture.1),
                });
            }
            (start, self.blocks.faces.len() as u32 - start)
        });
        self.by_model.insert(key, r);
        r
    }
}

// --------------------------------------------------------------------------
// Items

/// A baked item model: a sprite, or a mesh in item model space.
#[derive(Clone, Debug)]
pub enum ItemModel {
    /// `item/generated`: its `layer0` sprite's layer.
    Flat(u16),
    Mesh(Arc<crate::content::item_models::Mesh>),
}

/// An item definition's tree (`ItemModel.Unbaked`).
#[derive(Clone, Debug)]
enum Node {
    Model(usize),
    Condition {
        property: String,
        on_true: Box<Node>,
        on_false: Box<Node>,
    },
    Select {
        property: String,
        cases: Vec<(Vec<String>, Node)>,
        fallback: Option<Box<Node>>,
    },
    Range {
        property: String,
        normalize: bool,
        scale: f32,
        entries: Vec<(f32, Node)>,
        fallback: Option<Box<Node>>,
    },
    Composite(Vec<Node>),
    Empty,
    /// A model type the game can't draw (`special` and the like): the
    /// game's own model is drawn.
    Unsupported,
}

/// One taken-over item.
#[derive(Clone, Debug)]
pub struct ItemDef {
    root: Node,
    /// Whether any leaf is a mesh.
    pub has_mesh: bool,
}

/// Every taken-over item, by the game's item id.
#[derive(Clone, Debug, Default)]
pub struct Items {
    pub by_item: HashMap<u16, ItemDef>,
    pub models: Vec<ItemModel>,
}

fn strip_ns(s: &str) -> &str {
    s.strip_prefix("minecraft:").unwrap_or(s)
}

impl Items {
    /// The model `stack` shows (`ItemModelResolver`), if a pack took its
    /// item over and the leaf it reaches is one the game can draw.
    pub fn model(&self, stack: &crate::inventory::Stack) -> Option<&ItemModel> {
        let def = self.by_item.get(&stack.item.0)?;
        self.eval(&def.root, stack)
    }

    fn eval(&self, node: &Node, stack: &crate::inventory::Stack) -> Option<&ItemModel> {
        match node {
            Node::Model(i) => self.models.get(*i),
            Node::Empty | Node::Unsupported => None,
            Node::Composite(parts) => parts.iter().find_map(|p| self.eval(p, stack)),
            Node::Condition { property, on_true, on_false } => {
                let max = stack.item.durability().unwrap_or(0);
                let value = match strip_ns(property) {
                    "damaged" => max > 0 && stack.damage > 0,
                    "broken" => max > 0 && stack.damage + 1 >= max,
                    _ => false,
                };
                self.eval(if value { on_true } else { on_false }, stack)
            }
            Node::Select { property, cases, fallback } => {
                let value = match strip_ns(property) {
                    "display_context" => Some("gui"),
                    "main_hand" => Some("right"),
                    "charge_type" => Some("none"),
                    _ => None,
                };
                let case = value.and_then(|v| cases.iter().find(|(when, _)| when.iter().any(|w| w == v)));
                match (case, fallback) {
                    (Some((_, n)), _) => self.eval(n, stack),
                    (None, Some(f)) => self.eval(f, stack),
                    (None, None) => None,
                }
            }
            Node::Range { property, normalize, scale, entries, fallback } => {
                let value = match strip_ns(property) {
                    "count" => {
                        let max = f32::from(stack.item.max_stack().max(1));
                        let c = f32::from(stack.count);
                        if *normalize { (c / max).clamp(0.0, 1.0) } else { c.min(max) }
                    }
                    "damage" => {
                        let max = f32::from(stack.item.durability().unwrap_or(0));
                        let d = f32::from(stack.damage).clamp(0.0, max);
                        if *normalize { if max > 0.0 { d / max } else { 0.0 } } else { d }
                    }
                    _ => 0.0,
                } * scale;
                let entry = entries.iter().rev().find(|(t, _)| *t <= value);
                match (entry, fallback) {
                    (Some((_, n)), _) => self.eval(n, stack),
                    (None, Some(f)) => self.eval(f, stack),
                    (None, None) => None,
                }
            }
        }
    }
}

/// The models an item definition's `minecraft:model` leaves name.
fn leaf_ids(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(o) => {
            if o.get("type").and_then(Value::as_str).map(strip_ns) == Some("model")
                && let Some(m) = o.get("model").and_then(Value::as_str)
            {
                out.push(full_id(m));
            }
            o.values().for_each(|c| leaf_ids(c, out));
        }
        Value::Array(a) => a.iter().for_each(|c| leaf_ids(c, out)),
        _ => {}
    }
}

/// Builds the items: parses definitions, bakes each leaf's model once.
struct ItemBaker {
    items: Items,
    leaves: HashMap<String, Option<usize>>,
}

impl ItemBaker {
    fn node<F: Files + ?Sized>(
        &mut self,
        v: &Value,
        resolver: &mut Resolver<F>,
        layers: &mut Layers,
        files: &F,
        from_pack: &mut bool,
    ) -> Node {
        let ty = v.get("type").and_then(Value::as_str).map(strip_ns).unwrap_or("");
        macro_rules! child {
            ($v:expr) => {
                self.node($v, resolver, layers, files, from_pack)
            };
        }
        match ty {
            "model" => {
                let Some(id) = v.get("model").and_then(Value::as_str).map(full_id) else { return Node::Unsupported };
                match self.leaf(&id, resolver, layers, files, from_pack) {
                    Some(i) => Node::Model(i),
                    None => Node::Unsupported,
                }
            }
            "condition" => {
                let property = v.get("property").and_then(Value::as_str).unwrap_or("").to_string();
                let on_true = Box::new(child!(&v["on_true"]));
                let on_false = Box::new(child!(&v["on_false"]));
                Node::Condition { property, on_true, on_false }
            }
            "select" => {
                let property = v.get("property").and_then(Value::as_str).unwrap_or("").to_string();
                let mut cases = Vec::new();
                for c in v.get("cases").and_then(Value::as_array).into_iter().flatten() {
                    let when = match &c["when"] {
                        Value::Array(a) => a.iter().filter_map(|w| w.as_str().map(str::to_string)).collect(),
                        Value::String(s) => vec![s.clone()],
                        _ => Vec::new(),
                    };
                    let n = child!(&c["model"]);
                    cases.push((when, n));
                }
                let fallback = v.get("fallback").map(|f| Box::new(child!(f)));
                Node::Select { property, cases, fallback }
            }
            "range_dispatch" => {
                let property = v.get("property").and_then(Value::as_str).unwrap_or("").to_string();
                let mut entries = Vec::new();
                for e in v.get("entries").and_then(Value::as_array).into_iter().flatten() {
                    let t = e.get("threshold").and_then(Value::as_f64).unwrap_or(0.0) as f32;
                    let n = child!(&e["model"]);
                    entries.push((t, n));
                }
                entries.sort_by(|a, b| a.0.total_cmp(&b.0));
                let fallback = v.get("fallback").map(|f| Box::new(child!(f)));
                Node::Range {
                    property,
                    normalize: v.get("normalize").and_then(Value::as_bool).unwrap_or(true),
                    scale: v.get("scale").and_then(Value::as_f64).unwrap_or(1.0) as f32,
                    entries,
                    fallback,
                }
            }
            "composite" => {
                let mut parts = Vec::new();
                for m in v.get("models").and_then(Value::as_array).into_iter().flatten() {
                    parts.push(child!(m));
                }
                Node::Composite(parts)
            }
            "empty" => Node::Empty,
            _ => Node::Unsupported,
        }
    }

    fn leaf<F: Files + ?Sized>(
        &mut self,
        id: &str,
        resolver: &mut Resolver<F>,
        layers: &mut Layers,
        files: &F,
        from_pack: &mut bool,
    ) -> Option<usize> {
        let model = resolver.resolve(id)?;
        *from_pack |= model.from_pack;
        if let Some(&i) = self.leaves.get(id) {
            return i;
        }
        let baked = if model.has_elements() {
            Some(ItemModel::Mesh(Arc::new(item_mesh(&model, layers, files))))
        } else if model.generated {
            model.texture("layer0").map(|s| ItemModel::Flat(layers.get(files, s, None, false).0))
        } else {
            None
        };
        let i = baked.map(|m| {
            self.items.models.push(m);
            self.items.models.len() - 1
        });
        self.leaves.insert(id.to_string(), i);
        i
    }
}

fn display_of(model: &Resolved) -> crate::content::item_display::Display {
    use crate::content::item_display::{Display, Transform};
    let t = |name: &str| {
        let d = model.transform(name);
        // The game's transforms scale uniformly: Java's x scale.
        Transform::new(d.rotation, d.translation, d.scale[0])
    };
    Display {
        gui: t("gui"),
        ground: t("ground"),
        fixed: t("fixed"),
        first_person: t("firstperson_righthand"),
        third_person: t("thirdperson_righthand"),
        on_shelf: t("on_shelf"),
        front_light: model.front_light,
    }
}

fn item_mesh<F: Files + ?Sized>(model: &Resolved, layers: &mut Layers, files: &F) -> crate::content::item_models::Mesh {
    let quads = bake(model, Rotation::default())
        .into_iter()
        .map(|q| {
            let normal = (q.pos[1] - q.pos[0]).cross(q.pos[2] - q.pos[0]).normalize_or_zero();
            crate::world::colour_blocks::banner::Quad {
                corners: q.pos,
                uv: q.uv,
                layer: layers.get(files, &q.texture.0, None, false).0,
                normal,
                tint: None,
            }
        })
        .collect();
    crate::content::item_models::Mesh { quads, display: display_of(model) }
}

/// A flat sprite as a two-sided plane through the middle of the block, for
/// a taken-over item drawn where only meshes are (a stack whose
/// definition also reaches a mesh).
pub fn flat_mesh(layer: u16) -> crate::content::item_models::Mesh {
    use crate::world::colour_blocks::banner::Quad;
    let c = [Vec3::new(0.0, 0.0, 0.5), Vec3::new(1.0, 0.0, 0.5), Vec3::new(1.0, 1.0, 0.5), Vec3::new(0.0, 1.0, 0.5)];
    let uv = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let front = Quad { corners: c, uv, layer, normal: Vec3::Z, tint: None };
    let back = Quad {
        corners: [c[1], c[0], c[3], c[2]],
        uv: [uv[1], uv[0], uv[3], uv[2]],
        layer,
        normal: Vec3::NEG_Z,
        tint: None,
    };
    crate::content::item_models::Mesh { quads: vec![front, back], display: crate::content::item_display::GENERATED }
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
        self.blocks.models.is_empty() && self.items.by_item.is_empty()
    }
}

/// Bakes what `files` (the selected packs over Java's own) change. Without
/// any pack, nothing.
pub fn load(stack: &Stack) -> Baked {
    if !stack.has_packs() {
        return Baked::default();
    }
    bake_all(stack)
}

/// [`load`] over any [`Files`].
pub fn bake_all<F: Files + ?Sized>(files: &F) -> Baked {
    let mut resolver = Resolver::new(files);
    let mut layers = Layers::new();
    let mut blocks = BlockBaker::default();
    blocks.blocks.state = vec![0; STATE_CAPACITY];
    let mut defs: HashMap<&'static str, Option<(Arc<Value>, bool)>> = HashMap::new();
    let mut taken: std::collections::BTreeSet<&'static str> = Default::default();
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
                files.json("minecraft", &format!("blockstates/{id}.json")).map(|(v, p)| (Arc::new(v), p))
            })
            .clone()
        else {
            continue;
        };
        let props = crate::commands::blocks::properties(b);
        let Some(selected) = select(&def, &props) else { continue };
        let (multipart, lists) = match selected {
            Selected::Variants(c) => (false, vec![c]),
            Selected::Multipart(p) => (true, p),
        };
        let from_pack =
            def_from_pack || lists.iter().flatten().any(|c| resolver.resolve(&c.model).is_some_and(|m| m.from_pack));
        if !from_pack {
            continue;
        }
        let mut parts = Vec::new();
        for list in &lists {
            let mut part = Part { total: 0, choices: Vec::new() };
            for c in list {
                let (start, len) = blocks.bake(&mut resolver, &mut layers, files, b, c).unwrap_or((0, 0));
                part.total += c.weight;
                part.choices.push(BakedChoice { weight: c.weight, start, len });
            }
            parts.push(part);
        }
        let model = StateModel { multipart, parts };
        let index = match blocks.blocks.models.iter().position(|m| *m == model) {
            Some(i) => i,
            None => {
                blocks.blocks.models.push(model);
                blocks.blocks.models.len() - 1
            }
        };
        blocks.blocks.state[usize::from(state)] = index as u32 + 1;
        taken.insert(id);
    }
    blocks.blocks.ids = taken.into_iter().map(str::to_string).collect();
    if blocks.blocks.models.is_empty() {
        blocks.blocks.state.clear();
    }

    let mut items = ItemBaker { items: Items::default(), leaves: HashMap::new() };
    let registry = crate::java_registry::registry_names();
    let mut ids: Vec<&String> = vanilla().items.keys().collect();
    ids.sort();
    for id in ids {
        let Some((def, def_from_pack)) = files.json("minecraft", &format!("items/{id}.json")) else { continue };
        let english = registry["items"][id.as_str()].as_str().or_else(|| registry["blocks"][id.as_str()].as_str());
        let Some(item) = crate::java_registry::item(id, english.unwrap_or("")) else { continue };
        let mut models = Vec::new();
        leaf_ids(&def["model"], &mut models);
        let mut from_pack = def_from_pack || models.iter().any(|m| resolver.resolve(m).is_some_and(|r| r.from_pack));
        if !from_pack {
            continue;
        }
        let root = items.node(&def["model"], &mut resolver, &mut layers, files, &mut from_pack);
        let mut has_mesh = false;
        let mut leaves = vec![&root];
        while let Some(n) = leaves.pop() {
            match n {
                Node::Model(i) => has_mesh |= matches!(items.items.models[*i], ItemModel::Mesh(_)),
                Node::Condition { on_true, on_false, .. } => leaves.extend([&**on_true, &**on_false]),
                Node::Select { cases, fallback, .. } => {
                    leaves.extend(cases.iter().map(|c| &c.1));
                    leaves.extend(fallback.as_deref());
                }
                Node::Range { entries, fallback, .. } => {
                    leaves.extend(entries.iter().map(|c| &c.1));
                    leaves.extend(fallback.as_deref());
                }
                Node::Composite(p) => leaves.extend(p.iter()),
                Node::Empty | Node::Unsupported => {}
            }
        }
        items.items.by_item.entry(item.0).or_insert(ItemDef { root, has_mesh });
    }

    let mut warnings = std::mem::take(&mut resolver.warnings);
    if blocks.overflow > 0 {
        warnings.push(format!("{} block model faces past the face table were left out", blocks.overflow));
    }
    if layers.full > 0 {
        warnings.push(format!("{} pack textures past the reserved layers show the missing texture", layers.full));
    }
    Baked {
        blocks: blocks.blocks,
        items: items.items,
        #[cfg(feature = "client")]
        textures: layers.images,
        warnings,
    }
}

// --------------------------------------------------------------------------
// The models in use

static INSTALLED: RwLock<Option<Arc<Baked>>> = RwLock::new(None);

/// Makes `baked` the models drawn from now on (`None`, or an empty set:
/// the game's own).
pub fn install(baked: Option<Arc<Baked>>) {
    let baked = baked.filter(|b| !b.is_empty());
    *INSTALLED.write().unwrap_or_else(|e| e.into_inner()) = baked;
}

/// The models in use, if a pack took anything over.
pub fn installed() -> Option<Arc<Baked>> {
    INSTALLED.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// A taken-over item's model for `stack`.
pub fn item_model(stack: &crate::inventory::Stack) -> Option<ItemModel> {
    let guard = INSTALLED.read().unwrap_or_else(|e| e.into_inner());
    guard.as_ref()?.items.model(stack).cloned()
}

/// Whether a pack took `item` over with a 3D model.
pub fn has_item_mesh(item: crate::item::Item) -> bool {
    let guard = INSTALLED.read().unwrap_or_else(|e| e.into_inner());
    guard.as_ref().and_then(|b| b.items.by_item.get(&item.0)).is_some_and(|d| d.has_mesh)
}

/// The 3D model a pack gives `stack`, if any ([`crate::content::item_models::mesh`]).
pub fn item_mesh_for(stack: &crate::inventory::Stack) -> Option<crate::content::item_models::Mesh> {
    if !has_item_mesh(stack.item) {
        return None;
    }
    match item_model(stack)? {
        ItemModel::Mesh(m) => Some((*m).clone()),
        ItemModel::Flat(layer) => Some(flat_mesh(layer)),
    }
}

/// The flat sprite a pack gives `stack`, if any ([`crate::item::stack_flat_layer`]).
pub fn item_flat_layer(stack: &crate::inventory::Stack) -> Option<u16> {
    match item_model(stack)? {
        ItemModel::Flat(layer) => Some(layer),
        ItemModel::Mesh(_) => None,
    }
}

#[cfg(test)]
pub(crate) mod tests;
