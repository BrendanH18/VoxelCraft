//! Structure blocks and `/place template` share a per-server cache, the
//! world's generated files and the enabled packs' `structure/*.nbt`.
//! Placement follows `StructureTemplate.placeInWorld`.
//!
//! - the template's blocks (`StructureTemplate.load`: one palette, or one
//!   of `palettes` picked at random) in Java's order: full blocks, then the
//!   rest, then block entities, each by y, x and z (`buildInfoList`);
//! - each position mirrored then turned about the template's origin
//!   (`StructureTemplate.transform`), and each state mirrored then turned
//!   (`BlockState.mirror`, `BlockState.rotate`) by the rule Java's block
//!   class uses ([`RULES`], extracted from the 26.3 jar);
//! - below an integrity of 1, `BlockRotProcessor` leaves out each block
//!   whose draw from `StructureBlockEntity.createRandom(seed)` exceeds it
//!   (seed 0: the clock), after the palette's draw from the same source;
//! - block entity data loads into the placed block, a waterloggable block
//!   placed in a water source holds it (`LiquidSettings.APPLY_WATERLOGGING`),
//!   and without `strict` the placed blocks update their neighbours;
//! - entities: the template's entities are summoned with their data at the
//!   turned position, facing `Entity.rotate` and `Entity.mirror`'s way.
//!
//! The game ships no Mojang templates, so the vanilla pack's (villages,
//! ruins and the rest) aren't found; the record lists what else differs.

use std::sync::OnceLock;

use glam::{DVec3, IVec3};

use super::reader::{HERE, Parse, Position, Reader};
use super::{Server, Source, Target};
use crate::enchant::JavaRandom;
use crate::nbt::{Compound, Tag};
use crate::world::block::Block;

mod entities;
mod files;
mod preflight;
mod structure;
pub(crate) use structure::Templates;
pub(super) mod jigsaw;

/// `Rotation`, in its argument's names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rotation {
    None,
    Clockwise90,
    Clockwise180,
    Counterclockwise90,
}

/// `Mirror`, in its argument's names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mirror {
    None,
    LeftRight,
    FrontBack,
}

/// `/place template <template> [pos] [rotation] [mirror] [integrity]
/// [seed] [strict]`.
#[derive(Clone, Debug, PartialEq)]
pub struct TemplateCmd {
    pub id: String,
    pub pos: Position,
    pub rotation: Rotation,
    pub mirror: Mirror,
    pub integrity: f32,
    pub seed: i32,
    pub strict: bool,
}

/// The arguments after the id, as `PlaceCommand` registers them.
pub(super) fn parse(r: &mut Reader, id: String) -> Parse<TemplateCmd> {
    let mut cmd = TemplateCmd {
        id,
        pos: HERE,
        rotation: Rotation::None,
        mirror: Mirror::None,
        integrity: 1.0,
        seed: 0,
        strict: false,
    };
    if !r.more()? {
        return Ok(cmd);
    }
    cmd.pos = Position::parse(r, false, true)?;
    if !r.more()? {
        return Ok(cmd);
    }
    cmd.rotation = match r.literal(&["180", "clockwise_90", "counterclockwise_90", "none"])? {
        "180" => Rotation::Clockwise180,
        "clockwise_90" => Rotation::Clockwise90,
        "counterclockwise_90" => Rotation::Counterclockwise90,
        _ => Rotation::None,
    };
    if !r.more()? {
        return Ok(cmd);
    }
    cmd.mirror = match r.literal(&["front_back", "left_right", "none"])? {
        "front_back" => Mirror::FrontBack,
        "left_right" => Mirror::LeftRight,
        _ => Mirror::None,
    };
    if !r.more()? {
        return Ok(cmd);
    }
    cmd.integrity = r.float(0.0, 1.0)?;
    if !r.more()? {
        return Ok(cmd);
    }
    cmd.seed = r.int(i32::MIN, i32::MAX)?;
    if r.more()? {
        r.literal(&["strict"])?;
        cmd.strict = true;
    }
    Ok(cmd)
}

/// The template ids the packs supply (`SUGGEST_TEMPLATES`).
pub fn ids() -> Vec<String> {
    crate::datapack::active::active().map_or_else(Vec::new, |a| a.packs.ids("structure"))
}

/// A Java block state: id and properties.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct State {
    name: String,
    props: Vec<(String, String)>,
}

#[derive(Debug)]
struct BlockInfo {
    pos: IVec3,
    state: State,
    nbt: Option<Compound>,
}

#[derive(Debug)]
struct EntityInfo {
    pos: DVec3,
    block_pos: IVec3,
    nbt: Compound,
}

/// `StructureTemplate`.
#[derive(Debug)]
struct Template {
    size: IVec3,
    palettes: Vec<Vec<BlockInfo>>,
    entities: Vec<EntityInfo>,
}

fn ints(c: &Compound, key: &str) -> IVec3 {
    let list = c.list(key).unwrap_or(&[]);
    let at = |i: usize| list.get(i).and_then(Tag::as_i64).map_or(0, |n| n as i32);
    IVec3::new(at(0), at(1), at(2))
}

impl Template {
    /// `StructureTemplate.load` (without `DataFixers`: a template saved by
    /// an older version reads as it is).
    fn load(tag: &Compound) -> Self {
        let blocks = tag.list("blocks").unwrap_or(&[]);
        let palettes = match tag.list("palettes") {
            Some(lists) => {
                lists.iter().map(|p| Self::palette(if let Tag::List(l) = p { l } else { &[] }, blocks)).collect()
            }
            None => vec![Self::palette(tag.list("palette").unwrap_or(&[]), blocks)],
        };
        let entities = tag
            .list("entities")
            .unwrap_or(&[])
            .iter()
            .filter_map(Tag::as_compound)
            .filter_map(|e| {
                let pos = e.list("pos").unwrap_or(&[]);
                let at = |i: usize| pos.get(i).and_then(Tag::as_f64).unwrap_or(0.0);
                let pos = DVec3::new(at(0), at(1), at(2));
                let block_pos = if e.contains("blockPos") { ints(e, "blockPos") } else { pos.floor().as_ivec3() };
                Some(EntityInfo { pos, block_pos, nbt: e.compound("nbt")?.clone() })
            })
            .collect();
        Self { size: ints(tag, "size"), palettes, entities }
    }

    /// `loadPalette` and `buildInfoList`.
    fn palette(palette: &[Tag], blocks: &[Tag]) -> Vec<BlockInfo> {
        let states: Vec<State> = palette
            .iter()
            .map(|p| {
                let c = p.as_compound();
                let name = c.and_then(|c| c.string("Name")).unwrap_or("minecraft:air").to_string();
                let props = c
                    .and_then(|c| c.compound("Properties"))
                    .map(|p| {
                        let text = |v: &Tag| if let Tag::String(s) = v { Some(s.clone()) } else { None };
                        p.iter().filter_map(|(k, v)| Some((k.to_string(), text(v)?))).collect()
                    })
                    .unwrap_or_default();
                State { name, props }
            })
            .collect();
        let air = State { name: "minecraft:air".into(), props: Vec::new() };
        // Classify each palette entry once, even on a large pack template.
        let is_full: Vec<bool> = states.iter().map(full_block).collect();
        let (mut full, mut other, mut entities) = (Vec::new(), Vec::new(), Vec::new());
        for b in blocks.iter().filter_map(Tag::as_compound) {
            let index = b.int("state").and_then(|i| usize::try_from(i).ok()).unwrap_or(usize::MAX);
            let state = states.get(index).unwrap_or(&air).clone();
            let info = BlockInfo { pos: ints(b, "pos"), nbt: b.compound("nbt").cloned(), state };
            if info.nbt.is_some() {
                entities.push(info);
            } else if is_full.get(index) == Some(&true) {
                full.push(info);
            } else {
                other.push(info);
            }
        }
        for list in [&mut full, &mut other, &mut entities] {
            list.sort_by_key(|i| (i.pos.y, i.pos.x, i.pos.z));
        }
        full.into_iter().chain(other).chain(entities).collect()
    }
}

/// `!hasDynamicShape() && isCollisionShapeFullBlock`.
fn full_block(state: &State) -> bool {
    const DYNAMIC: [&str; 7] =
        ["moving_piston", "bamboo", "scaffolding", "powder_snow", "pointed_dripstone", "sulfur_spike", "firefly_bush"];
    let id = state.name.strip_prefix("minecraft:").unwrap_or(&state.name);
    !DYNAMIC.contains(&id) && crate::world::mount_states::collision_is_full(game_block(state))
}

fn game_block(state: &State) -> Block {
    super::blocks::from_java_state(&state.name, &state.props)
}

/// `StructureTemplate.transform` about the origin.
pub(crate) fn transform(p: IVec3, mirror: Mirror, rotation: Rotation) -> IVec3 {
    let (mut x, y, mut z) = (p.x, p.y, p.z);
    // A file's positions may be any int.
    match mirror {
        Mirror::LeftRight => z = z.wrapping_neg(),
        Mirror::FrontBack => x = x.wrapping_neg(),
        Mirror::None => {}
    }
    match rotation {
        Rotation::Counterclockwise90 => IVec3::new(z, y, x.wrapping_neg()),
        Rotation::Clockwise90 => IVec3::new(z.wrapping_neg(), y, x),
        Rotation::Clockwise180 => IVec3::new(x.wrapping_neg(), y, z.wrapping_neg()),
        Rotation::None => IVec3::new(x, y, z),
    }
}

/// `StructureTemplate.transform` of an entity's position.
fn transform_vec(p: DVec3, mirror: Mirror, rotation: Rotation) -> DVec3 {
    let (mut x, y, mut z) = (p.x, p.y, p.z);
    match mirror {
        Mirror::LeftRight => z = 1.0 - z,
        Mirror::FrontBack => x = 1.0 - x,
        Mirror::None => {}
    }
    match rotation {
        Rotation::Counterclockwise90 => DVec3::new(z, y, 1.0 - x),
        Rotation::Clockwise90 => DVec3::new(1.0 - z, y, x),
        Rotation::Clockwise180 => DVec3::new(1.0 - x, y, 1.0 - z),
        Rotation::None => DVec3::new(x, y, z),
    }
}

/// The horizontal directions, clockwise from north.
const SIDES: [&str; 4] = ["north", "east", "south", "west"];

impl Rotation {
    fn turns(self) -> usize {
        match self {
            Rotation::None => 0,
            Rotation::Clockwise90 => 1,
            Rotation::Clockwise180 => 2,
            Rotation::Counterclockwise90 => 3,
        }
    }

    /// `Rotation.rotate(Direction)` on a horizontal direction's name.
    fn side(self, d: &str) -> Option<&'static str> {
        let i = SIDES.iter().position(|s| *s == d)?;
        Some(SIDES[(i + self.turns()) % 4])
    }

    /// `Rotation.rotate(int, 16)`.
    fn sixteenth(self, r: i32) -> i32 {
        (r + 4 * self.turns() as i32).rem_euclid(16)
    }
}

impl Mirror {
    /// `Mirror.mirror(Direction)` on a horizontal direction's name.
    fn side(self, d: &str) -> Option<&'static str> {
        let i = SIDES.iter().position(|s| *s == d)?;
        let across = match self {
            Mirror::LeftRight => i % 2 == 0,
            Mirror::FrontBack => i % 2 == 1,
            Mirror::None => false,
        };
        Some(SIDES[if across { (i + 2) % 4 } else { i }])
    }

    /// `Mirror.mirror(int, 16)`.
    fn sixteenth(self, r: i32) -> i32 {
        let r = if r > 8 { r - 16 } else { r };
        match self {
            Mirror::LeftRight => (8 - r + 16).rem_euclid(16),
            Mirror::FrontBack => (16 - r).rem_euclid(16),
            Mirror::None => r.rem_euclid(16),
        }
    }
}

/// A value made of direction names ("north_east", "ascending_west",
/// "up_north") with each horizontal one turned.
fn words(v: &str, f: &dyn Fn(&str) -> Option<&'static str>) -> String {
    v.split('_').map(|w| f(w).unwrap_or(w)).collect::<Vec<_>>().join("_")
}

/// `RailShape`'s names after turning: north or south before east or west.
fn rail_shape(v: &str, f: &dyn Fn(&str) -> Option<&'static str>) -> String {
    let turned = words(v, f);
    if turned.starts_with("ascending_") {
        return turned;
    }
    let Some((a, b)) = turned.split_once('_') else { return turned };
    let z = |w: &str| w == "north" || w == "south";
    match (z(a), z(b)) {
        (true, true) => "north_south".into(),
        (false, false) => "east_west".into(),
        (true, false) => format!("{a}_{b}"),
        (false, true) => format!("{b}_{a}"),
    }
}

/// The property rule both transforms share (see `tools/JavaBlockTransforms.java`).
fn generic(
    props: &[(String, String)],
    f: &dyn Fn(&str) -> Option<&'static str>,
    sixteenth: &dyn Fn(i32) -> i32,
    quarter: bool,
) -> Vec<(String, String)> {
    let mut out = props.to_vec();
    for (key, value) in props {
        let set = |out: &mut Vec<(String, String)>, k: &str, v: String| {
            if let Some(slot) = out.iter_mut().find(|(have, _)| have == k) {
                slot.1 = v;
            }
        };
        match key.as_str() {
            "facing" => {
                if let Some(d) = f(value) {
                    set(&mut out, key, d.into());
                }
            }
            "axis" if quarter && (value == "x" || value == "z") => {
                set(&mut out, key, if value == "x" { "z" } else { "x" }.into());
            }
            "rotation" => {
                if let Ok(r) = value.parse::<i32>() {
                    set(&mut out, key, sixteenth(r).to_string());
                }
            }
            "shape" if !value.contains("left") && !value.contains("right") && value != "straight" => {
                set(&mut out, key, rail_shape(value, f));
            }
            "orientation" => set(&mut out, key, words(value, f)),
            _ => {
                if let Some(d) = f(key) {
                    set(&mut out, d, value.clone());
                }
            }
        }
    }
    out
}

/// How Java's block class mirrors its states.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MirrorRule {
    None,
    Generic,
    Stairs,
    Door,
}

/// `tests/fixtures/java/26.3/block_transforms.json`: for each block whose
/// states turn or mirror, whether it turns and how it mirrors.
static RULES: &str = include_str!("../../tests/fixtures/java/26.3/block_transforms.json");

fn rules(id: &str) -> (bool, MirrorRule) {
    static TABLE: OnceLock<rustc_hash::FxHashMap<String, (bool, MirrorRule)>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        let v: serde_json::Value = serde_json::from_str(RULES).expect("block_transforms.json");
        let blocks = v["blocks"].as_object().expect("blocks");
        blocks
            .iter()
            .map(|(id, r)| {
                let mirror = match r[1].as_str() {
                    Some("generic") => MirrorRule::Generic,
                    Some("stairs") => MirrorRule::Stairs,
                    Some("door") => MirrorRule::Door,
                    _ => MirrorRule::None,
                };
                (id.clone(), (r[0] == "generic", mirror))
            })
            .collect()
    });
    table.get(id.strip_prefix("minecraft:").unwrap_or(id)).copied().unwrap_or((false, MirrorRule::None))
}

impl State {
    fn get(&self, key: &str) -> Option<&str> {
        self.props.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    fn set(&mut self, key: &str, value: &str) {
        if let Some(slot) = self.props.iter_mut().find(|(k, _)| k == key) {
            slot.1 = value.to_string();
        }
    }

    /// `BlockState.mirror`.
    fn mirrored(mut self, m: Mirror) -> Self {
        if m == Mirror::None {
            return self;
        }
        match rules(&self.name).1 {
            MirrorRule::None => {}
            MirrorRule::Generic => self.props = generic(&self.props, &|d| m.side(d), &|r| m.sixteenth(r), false),
            MirrorRule::Door => {
                let hinge = self.get("hinge").map(|h| if h == "left" { "right" } else { "left" });
                self.props = generic(&self.props, &|d| m.side(d), &|r| m.sixteenth(r), false);
                if let Some(h) = hinge {
                    self.set("hinge", h);
                }
            }
            MirrorRule::Stairs => {
                let Some(facing) = self.get("facing").and_then(|f| SIDES.iter().position(|s| *s == f)) else {
                    return self;
                };
                let across = (m == Mirror::LeftRight && facing % 2 == 0) || (m == Mirror::FrontBack && facing % 2 == 1);
                if across {
                    self.set("facing", SIDES[(facing + 2) % 4]);
                    let shape = match (self.get("shape"), m) {
                        (Some("outer_left"), _) => Some("outer_right"),
                        (Some("outer_right"), _) => Some("outer_left"),
                        (Some("inner_left"), Mirror::LeftRight) => Some("inner_right"),
                        (Some("inner_right"), Mirror::LeftRight) => Some("inner_left"),
                        _ => None,
                    };
                    if let Some(shape) = shape {
                        self.set("shape", shape);
                    }
                }
            }
        }
        self
    }

    /// `BlockState.rotate`.
    fn rotated(mut self, r: Rotation) -> Self {
        if r != Rotation::None && rules(&self.name).0 {
            let quarter = matches!(r, Rotation::Clockwise90 | Rotation::Counterclockwise90);
            self.props = generic(&self.props, &|d| r.side(d), &|n| r.sixteenth(n), quarter);
        }
        self
    }
}

/// `StructureBlockEntity.createRandom`: seed 0 is the clock's.
fn create_random(seed: i64) -> JavaRandom {
    if seed == 0 {
        let millis = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        JavaRandom::new(millis as i64)
    } else {
        JavaRandom::new(seed)
    }
}

/// `Mth.wrapDegrees`: an angle in [-180, 180).
fn wrap_degrees(angle: f32) -> f32 {
    let a = angle % 360.0;
    let a = if a >= 180.0 { a - 360.0 } else { a };
    if a < -180.0 { a + 360.0 } else { a }
}

/// `Mth.getSeed`.
fn position_seed(p: IVec3) -> i64 {
    let seed = i64::from(p.x.wrapping_mul(3_129_871)) ^ i64::from(p.z).wrapping_mul(116_129_781) ^ i64::from(p.y);
    let seed = seed.wrapping_mul(seed).wrapping_mul(42_317_861).wrapping_add(seed.wrapping_mul(11));
    seed >> 16
}

/// Keep the chosen palette and its random source together while checking
/// all destination chunks. Never reroll the palette between check and use.
struct Placement<'a> {
    blocks: &'a [BlockInfo],
    entities: &'a [EntityInfo],
    rot: Option<JavaRandom>,
    seed: i64,
}

impl Server<'_> {
    pub(super) fn place_template(&mut self, source: &Source, cmd: &TemplateCmd) -> Result<i32, String> {
        let level = self.source_level(source)?;
        let pos = self.loaded_block(source, level, cmd.pos)?;
        let invalid = || format!("There is no template with ID \"{}\"", cmd.id);
        let found = self.lookup_structure(&cmd.id).ok_or_else(invalid)?;
        let template = &found.template;
        // Java checks the box before it is turned, as here; a file's size
        // may be any int.
        self.chunks_loaded(level, pos, pos.wrapping_add(template.size))?;
        // v1.13 Track 7: a mod pays for its blocks and entities first.
        self.mod_pays(|| {
            let blocks = template.palettes.first().map_or(&[][..], Vec::as_slice);
            let data = blocks.iter().filter_map(|b| b.nbt.as_ref()).chain(template.entities.iter().map(|e| &e.nbt));
            super::run::block_cost(blocks.len() as i64)
                + 100 * template.entities.len() as u64
                + 3 * data.map(Compound::weight).sum::<u64>()
        })?;
        let (placement, chunks) = self.plan_template(level, pos, template, cmd, i64::from(cmd.seed), false)?;
        chunks.load(self, level)?;
        self.put_prepared(level, pos, cmd, placement);
        self.say(format!("Loaded template \"{}\" at {}, {}, {}", cmd.id, pos.x, pos.y, pos.z));
        Ok(1)
    }

    /// StructureTemplate.placeInWorld draws once per randomizable
    /// container, even when the template saved explicit inventory slots.
    /// JigsawPlacement supplies the level's own random source.
    fn load_template_block_data(
        &mut self,
        level: usize,
        p: IVec3,
        block: Block,
        nbt: &Compound,
        random: Option<&mut JavaRandom>,
    ) {
        if crate::world::chest::is_chest(block) || crate::world::utilities::decorated_pot_of(block).is_some() {
            let seed = match random {
                Some(rng) => rng.next_long(),
                None => self.levels[level].world.roll() as i64,
            };
            if nbt.contains("LootTable") {
                let mut data = nbt.clone();
                data.put("LootTableSeed", Tag::Long(seed));
                self.load_block_data(level, p, &data);
                return;
            }
        }
        self.load_block_data(level, p, nbt);
    }

    fn plan_template<'a>(
        &self,
        level: usize,
        origin: IVec3,
        t: &'a Template,
        cmd: &TemplateCmd,
        seed: i64,
        ignore_entities: bool,
    ) -> Result<(Placement<'a>, preflight::Missing), String> {
        if t.palettes.is_empty() {
            return Err("Failed to place template".into());
        }
        // `getRandomPalette` draws from the processor's source when there is
        // one, else from one seeded by the position.
        let mut rot = (cmd.integrity < 1.0).then(|| create_random(seed));
        let count = t.palettes.len() as i32;
        let palette = match &mut rot {
            Some(r) => r.next_bounded(count),
            None => JavaRandom::new(position_seed(origin)).next_bounded(count),
        };
        let blocks = &t.palettes[palette as usize];
        if (blocks.is_empty() && t.entities.is_empty()) || t.size.min_element() < 1 {
            return Err("Failed to place template".into());
        }
        let entities = if ignore_entities { &[][..] } else { &t.entities };
        let chunks = self.template_chunks(level, origin, t.size, cmd, blocks, entities)?;
        Ok((Placement { blocks, entities, rot, seed }, chunks))
    }

    fn put_prepared(&mut self, level: usize, origin: IVec3, cmd: &TemplateCmd, placement: Placement<'_>) {
        let Placement { blocks, entities, mut rot, seed } = placement;
        // PlaceCommand and StructureBlockEntity use a separate source for
        // the loot seeds. Palette and integrity draws must not advance it.
        let mut loot = create_random(seed);
        let mut placed = Vec::new();
        for info in blocks {
            // `BlockRotProcessor`: a block stays when its draw is within the
            // integrity.
            if let Some(r) = &mut rot
                && r.next_float() > cmd.integrity
            {
                continue;
            }
            let p = transform(info.pos, cmd.mirror, cmd.rotation).wrapping_add(origin);
            let state = info.state.clone().mirrored(cmd.mirror).rotated(cmd.rotation);
            let world = &mut *self.levels[level].world;
            let Some(old) = world.get_block(p) else { continue };
            let block = game_block(&state);
            // `APPLY_WATERLOGGING`: a waterloggable block takes a source.
            let block = if block == Block::AIR { block } else { crate::world::waterlog::carried(old, block) };
            // A block entity's old data goes first (Java sets a barrier).
            // A changed facing or kind may still share its old entity,
            // including the identity and activation state of a command block.
            if info.nbt.is_some() && old != Block::AIR {
                world.place_by_command(p, Block::AIR, true);
            }
            if world.place_template_block(p, block, cmd.strict, info.nbt.is_some()) {
                placed.push((p, old));
                if let Some(nbt) = &info.nbt {
                    self.load_template_block_data(level, p, block, nbt, Some(&mut loot));
                }
            }
        }
        if !cmd.strict {
            for &(p, old) in &placed {
                self.levels[level].world.updated_by_command(p, old);
            }
        }
        for e in entities {
            let at = transform_vec(e.pos, cmd.mirror, cmd.rotation) + origin.as_dvec3();
            if e.nbt.contains("block_pos") {
                let p = origin.wrapping_add(transform(e.block_pos, cmd.mirror, cmd.rotation));
                let mut data = e.nbt.clone();
                data.put("block_pos", Tag::IntArray(p.to_array().into()));
                self.put_template_entity(level, at, &data, cmd);
            } else {
                self.put_template_entity(level, at, &e.nbt, cmd);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(name: &str, props: &[(&str, &str)]) -> State {
        State { name: name.into(), props: props.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect() }
    }

    #[test]
    fn states_turn_and_mirror_as_javas_classes_do() {
        let stairs = state("minecraft:oak_stairs", &[("facing", "north"), ("half", "bottom"), ("shape", "inner_left")]);
        assert_eq!(stairs.clone().rotated(Rotation::Clockwise90).get("facing"), Some("east"));
        let m = stairs.clone().mirrored(Mirror::LeftRight);
        assert_eq!((m.get("facing"), m.get("shape")), (Some("south"), Some("inner_right")));
        let m = stairs.mirrored(Mirror::FrontBack);
        assert_eq!((m.get("facing"), m.get("shape")), (Some("north"), Some("inner_left")), "along the mirror");
        let door = state("minecraft:oak_door", &[("facing", "east"), ("hinge", "left")]);
        let m = door.mirrored(Mirror::FrontBack);
        assert_eq!((m.get("facing"), m.get("hinge")), (Some("west"), Some("right")));
        let log = state("minecraft:oak_log", &[("axis", "x")]);
        assert_eq!(log.clone().rotated(Rotation::Counterclockwise90).get("axis"), Some("z"));
        assert_eq!(log.mirrored(Mirror::LeftRight).get("axis"), Some("x"));
        let sign = state("minecraft:oak_sign", &[("rotation", "3")]);
        assert_eq!(sign.clone().rotated(Rotation::Clockwise90).get("rotation"), Some("7"));
        assert_eq!(sign.clone().mirrored(Mirror::LeftRight).get("rotation"), Some("5"));
        assert_eq!(sign.mirrored(Mirror::FrontBack).get("rotation"), Some("13"));
        let fence = state(
            "minecraft:oak_fence",
            &[("north", "true"), ("east", "false"), ("south", "false"), ("west", "false")],
        );
        let turned = fence.rotated(Rotation::Clockwise90);
        assert_eq!((turned.get("north"), turned.get("east")), (Some("false"), Some("true")));
        let rail = state("minecraft:rail", &[("shape", "south_east")]);
        assert_eq!(rail.clone().rotated(Rotation::Clockwise90).get("shape"), Some("south_west"));
        assert_eq!(rail.mirrored(Mirror::FrontBack).get("shape"), Some("south_west"));
        // A block Java's class doesn't turn keeps its state.
        let fire = state("minecraft:fire", &[("north", "true"), ("east", "false")]);
        assert_eq!(fire.clone().rotated(Rotation::Clockwise90), fire);
    }

    #[test]
    fn jigsaw_rotates_and_mirrors_front_and_top() {
        use super::super::blocks::{java_id, properties, with_property};
        for (before, cw, lr, fb) in [
            ("north_up", "east_up", "south_up", "north_up"),
            ("east_up", "south_up", "east_up", "west_up"),
            ("down_east", "down_south", "down_east", "down_west"),
            ("up_south", "up_west", "up_north", "up_south"),
        ] {
            let jig = with_property(Block::JIGSAW, "orientation", before).unwrap();
            let input = state(java_id(jig), &properties(jig));
            for (output, expected) in [
                (input.clone().rotated(Rotation::Clockwise90), cw),
                (input.clone().mirrored(Mirror::LeftRight), lr),
                (input.mirrored(Mirror::FrontBack), fb),
            ] {
                assert_eq!(output.get("orientation"), Some(expected));
                assert!(with_property(jig, "orientation", expected).unwrap().is_jigsaw());
            }
        }
    }

    /// v1.14 Track 1: what hangs, lies and faces goes round with the
    /// structure it is in, and keeps its amount and whether it is open.
    #[test]
    fn wall_torches_pillars_petals_and_barrels_turn_with_their_structure() {
        use super::super::blocks::{java_id, properties, state_codec};
        use crate::world::{block::Facing, petals, turned_blocks, wall_torches};
        use serde_json::json;
        let through = |b: Block, turn: &dyn Fn(State) -> State| {
            let turned = turn(state(java_id(b), &properties(b)));
            let props: serde_json::Map<_, _> = turned.props.iter().map(|(k, v)| (k.clone(), json!(v))).collect();
            state_codec(&json!({"id": turned.name, "properties": props}), "b").unwrap()
        };
        for b in (wall_torches::FIRST..=petals::LAST).map(Block) {
            let clockwise = through(b, &|s| s.rotated(Rotation::Clockwise90));
            let mirrored = through(b, &|s| s.mirrored(Mirror::LeftRight));
            let across = |f: Facing| if f.offset().z != 0 { f.opposite() } else { f };
            let (want, want_mirrored) = if let Some((soul, f)) = wall_torches::state(b) {
                (wall_torches::block(soul, f.clockwise()), wall_torches::block(soul, across(f)))
            } else if let Some(p) = petals::state(b) {
                (
                    petals::block(p.family, p.facing.clockwise(), p.amount),
                    petals::block(p.family, across(p.facing), p.amount),
                )
            } else if let Some(axis) = turned_blocks::axis(b) {
                (turned_blocks::along(b.base(), 3 - axis), b)
            } else {
                let (open, f) = turned_blocks::barrel(b).unwrap();
                let turned = Facing::from_offset(f).map_or(f, |f| f.clockwise().offset());
                let find = |want: IVec3| {
                    (32562..=32567).map(Block).find(|&b| turned_blocks::barrel(b) == Some((open, want))).unwrap()
                };
                (find(turned), find(IVec3::new(f.x, f.y, -f.z)))
            };
            assert_eq!(clockwise, want, "{b:?} {}", b.name());
            assert_eq!(mirrored, want_mirrored, "{b:?} {}", b.name());
        }
    }

    #[test]
    fn positions_turn_about_the_origin() {
        let p = IVec3::new(2, 1, 3);
        assert_eq!(transform(p, Mirror::None, Rotation::Clockwise90), IVec3::new(-3, 1, 2));
        assert_eq!(transform(p, Mirror::LeftRight, Rotation::None), IVec3::new(2, 1, -3));
        assert_eq!(transform(p, Mirror::FrontBack, Rotation::Clockwise180), IVec3::new(2, 1, -3));
        let v = DVec3::new(0.5, 0.0, 0.25);
        assert_eq!(transform_vec(v, Mirror::None, Rotation::Clockwise90), DVec3::new(0.75, 0.0, 0.5));
        assert_eq!(position_seed(IVec3::ZERO), 0);
    }
}
