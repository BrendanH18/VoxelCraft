//! Java 26.3's cave features (R7b, GEN-02c): the lush caves'
//! `VegetationPatchFeature` and `WaterloggedVegetationPatchFeature` (moss
//! patches, clay pools with dripleaves), `RootSystemFeature` (rooted azalea
//! trees), `MultifaceGrowthFeature` with the sculk vein's spreader,
//! `SculkPatchFeature` with the world generation `SculkSpreader`, and the
//! dripstone caves' `SpeleothemFeature`, `SpeleothemClusterFeature` and
//! `LargeDripstoneFeature` (with `SpeleothemUtils` and `Column.scan`).
//!
//! v1.9 Track 5 (generation 11, Java 26.4): `LargeSpeleothemFeature`
//! (26.4's `LargeDripstoneFeature` with a `base_block`, the ice caves'
//! `large_icicle` in packed ice), `SpeleothemClusterFeature`'s
//! `placement_options` (the ice caves' `icicle_cluster` hangs from
//! ceilings only, into air only, with its column's base `attached`) and,
//! for every cluster in generation 11, 26.4's clamp of each speleothem to
//! the free cells before it (`getAvailableSpeleothemHeight`).

use glam::IVec3;
use rustc_hash::FxHashSet;
use serde_json::Value;

use super::{DIRECTIONS, HORIZONTAL, JavaRandom, Level, air, float, in_set, in_tag, int, provide_state, solid, sturdy};
use crate::world::block::Block;
use crate::world::cave_blocks::{self as cb, Multiface, Phase};
use crate::world::overworld_blocks::{self as ob, Thickness};
use crate::world::structure::Rng;

fn num(v: &Value, k: &str, default: i64) -> i32 {
    v.get(k).and_then(Value::as_i64).unwrap_or(default) as i32
}

fn fnum(v: &Value, k: &str, default: f64) -> f32 {
    v.get(k).and_then(Value::as_f64).unwrap_or(default) as f32
}

fn opposite(i: usize) -> usize {
    i ^ 1
}

// --- vegetation patches ------------------------------------------------

/// `VegetationPatchFeature.place` (`waterlogged`: the clay pools'
/// `WaterloggedVegetationPatchFeature`).
pub fn vegetation_patch(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, origin: IVec3, waterlogged: bool) -> bool {
    let xr = int(&cfg["xz_radius"], rng) + 1;
    let zr = int(&cfg["xz_radius"], rng) + 1;
    let ceiling = cfg["surface"].as_str() == Some("ceiling");
    // `CaveSurface.getDirection`: toward the surface's block.
    let inwards = if ceiling { IVec3::Y } else { IVec3::NEG_Y };
    let range = num(cfg, "vertical_range", 1);
    let edge_chance = fnum(cfg, "extra_edge_column_chance", 0.0);
    let bottom_chance = fnum(cfg, "extra_bottom_block_chance", 0.0);
    let mut surface: Vec<IVec3> = Vec::new();
    let mut seen = FxHashSet::default();
    for dx in -xr..=xr {
        let x_edge = dx == -xr || dx == xr;
        for dz in -zr..=zr {
            let z_edge = dz == -zr || dz == zr;
            let corner = x_edge && z_edge;
            let edge_only = (x_edge || z_edge) && !corner;
            if corner || (edge_only && (edge_chance == 0.0 || rng.next_float() > edge_chance)) {
                continue;
            }
            let mut pos = origin + IVec3::new(dx, 0, dz);
            let mut k = 0;
            while air(level.get(pos)) && k < range {
                pos += inwards;
                k += 1;
            }
            let mut k = 0;
            while !air(level.get(pos)) && k < range {
                pos -= inwards;
                k += 1;
            }
            let below = pos + inwards;
            if !air(level.get(pos)) || !sturdy(level.get(below), -inwards) {
                continue;
            }
            let depth = int(&cfg["depth"], rng) + i32::from(bottom_chance > 0.0 && rng.next_float() < bottom_chance);
            // `placeGround`.
            let mut at = below;
            let mut placed = true;
            for i in 0..depth {
                let state = provide_state(&cfg["ground_state"], level, rng, at);
                let here = level.get(at);
                if super::norm(state) != super::norm(here) {
                    if !in_set(&cfg["replaceable"], here) {
                        placed = i != 0;
                        break;
                    }
                    level.set(at, state);
                    at += inwards;
                }
            }
            if placed && seen.insert(below) {
                surface.push(below);
            }
        }
    }
    if waterlogged {
        // Ground positions with a sturdy face on every side but up become
        // water.
        let exposed = |level: &mut dyn Level, p: IVec3| {
            [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X, IVec3::NEG_Y]
                .into_iter()
                .any(|d| !sturdy(level.get(p + d), -d))
        };
        let water: Vec<IVec3> = surface.iter().copied().filter(|&p| !exposed(level, p)).collect();
        for &p in &water {
            level.set(p, Block::WATER);
        }
        surface = water;
    }
    let chance = fnum(cfg, "vegetation_chance", 0.0);
    for &p in &surface {
        if chance > 0.0 && rng.next_float() < chance {
            // The waterlogged patch places its plant in the water itself.
            let at = if waterlogged { p } else { p - inwards };
            let placed = super::place_placed(&cfg["vegetation_feature"], level, rng, at);
            if waterlogged && placed {
                let b = level.get(p);
                if b.waterloggable() && !b.is_waterlogged() {
                    level.set(p, b.with_water(true));
                }
            }
        }
    }
    !surface.is_empty()
}

// --- root system (rooted azalea trees) ---------------------------------

/// `RootSystemFeature.place`.
pub fn root_system(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, origin: IVec3) -> bool {
    if !air(level.get(origin)) {
        return false;
    }
    let max_height = num(cfg, "root_column_max_height", 100);
    let mut working = origin;
    let mut grown_at = None;
    for y in 0..max_height {
        working += IVec3::Y;
        if level.heightmap("WORLD_SURFACE", working.x, working.z) < working.y {
            break;
        }
        if super::test(&cfg["allowed_tree_position"], level, working) && space_for_tree(cfg, level, working) {
            let below = level.get(working - IVec3::Y);
            if below == Block::LAVA || !solid(below) {
                break;
            }
            if super::place_placed(&cfg["feature"], level, rng, working) {
                grown_at = Some(origin.y + y);
            }
            break;
        }
    }
    if let Some(target) = grown_at {
        // `placeDirt`: rooted dirt in the column up to the tree.
        let radius = num(cfg, "root_radius", 3);
        let attempts = num(cfg, "root_placement_attempts", 20);
        for y in origin.y..target {
            for _ in 0..attempts {
                let p = IVec3::new(
                    origin.x + rng.next_int(radius) - rng.next_int(radius),
                    y,
                    origin.z + rng.next_int(radius) - rng.next_int(radius),
                );
                let b = level.get(p);
                if in_set(&cfg["root_replaceable"], b) {
                    let r = provide_state(&cfg["root_state_provider"], level, rng, p);
                    level.set(p, r);
                }
            }
        }
        // `placeRoots`: hanging roots under sturdy ceilings round the origin.
        let (hr, span) = (num(cfg, "hanging_root_radius", 3), num(cfg, "hanging_roots_vertical_span", 2));
        for _ in 0..num(cfg, "hanging_root_placement_attempts", 20) {
            let p = origin
                + IVec3::new(
                    rng.next_int(hr) - rng.next_int(hr),
                    rng.next_int(span) - rng.next_int(span),
                    rng.next_int(hr) - rng.next_int(hr),
                );
            if air(level.get(p)) {
                let b = provide_state(&cfg["hanging_root_state_provider"], level, rng, p);
                if super::survives(b, level, p) && sturdy(level.get(p + IVec3::Y), IVec3::NEG_Y) {
                    level.set(p, b);
                }
            }
        }
    }
    true
}

fn space_for_tree(cfg: &Value, level: &mut dyn Level, p: IVec3) -> bool {
    let water = num(cfg, "allowed_vertical_water_for_tree", 0);
    for i in 1..=num(cfg, "required_vertical_space_for_tree", 1) {
        let b = level.get(p + IVec3::Y * i);
        if !(air(b) || (i < water && b.is_water())) {
            return false;
        }
    }
    let distance = num(cfg, "level_test_distance", 0);
    if distance > 0 {
        let dev = num(cfg, "max_level_deviation", 0);
        // `Direction.from2DDataValue`: south, west, north, east.
        for d in [IVec3::Z, IVec3::NEG_X, IVec3::NEG_Z, IVec3::X] {
            let corner = p + d * distance;
            if air(level.get(corner - IVec3::Y * dev)) || !air(level.get(corner + IVec3::Y * dev)) {
                return false;
            }
        }
    }
    true
}

// --- multiface growth and the sculk vein's spreader --------------------

fn vein(b: Block) -> Option<(u8, bool)> {
    match cb::multiface_of(b) {
        Some((Multiface::SculkVein, faces, wet)) => Some((faces, wet)),
        _ => None,
    }
}

/// `MultifaceGrowthFeature.place` for the sculk vein (`sculk_vein`).
pub fn multiface_growth(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, origin: IVec3) -> bool {
    let kind = super::multiface_kind(cfg["block"].as_str().unwrap_or("")).unwrap_or(Multiface::SculkVein);
    let here = level.get(origin);
    if !(air(here) || here == Block::WATER) {
        return false;
    }
    let mut valid: Vec<usize> = Vec::new();
    if cfg["can_place_on_ceiling"].as_bool().unwrap_or(false) {
        valid.push(1);
    }
    if cfg["can_place_on_floor"].as_bool().unwrap_or(false) {
        valid.push(0);
    }
    if cfg["can_place_on_wall"].as_bool().unwrap_or(false) {
        // `Plane.HORIZONTAL`: north, east, south, west.
        valid.extend([2, 5, 3, 4]);
    }
    let range = num(cfg, "search_range", 10);
    let spread = fnum(cfg, "chance_of_spreading", 0.5);
    let mut dirs = valid.clone();
    rng.shuffle(&mut dirs);
    if grow_if_possible(cfg, kind, level, rng, origin, here, &dirs, spread) {
        return true;
    }
    for &search in &dirs {
        let mut placement: Vec<usize> = valid.iter().copied().filter(|&d| d != opposite(search)).collect();
        rng.shuffle(&mut placement);
        let mut pos = origin;
        for _ in 0..range {
            pos += DIRECTIONS[search];
            let state = level.get(pos);
            if !(air(state) || state == Block::WATER) && cb::multiface_of(state).map(|m| m.0) != Some(kind) {
                break;
            }
            if grow_if_possible(cfg, kind, level, rng, pos, state, &placement, spread) {
                return true;
            }
        }
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn grow_if_possible(
    cfg: &Value,
    kind: Multiface,
    level: &mut dyn Level,
    rng: &mut Rng,
    pos: IVec3,
    old: Block,
    dirs: &[usize],
    spread: f32,
) -> bool {
    for &d in dirs {
        let neighbour = level.get(pos + DIRECTIONS[d]);
        if in_set(&cfg["can_be_placed_on"], neighbour) {
            let Some(state) = multiface_state(kind, old, d, neighbour) else { return false };
            level.set(pos, state);
            if rng.next_float() < spread {
                // `spreadFromFaceTowardRandomDirection`.
                let mut order = [0usize, 1, 2, 3, 4, 5];
                rng.shuffle(&mut order);
                for toward in order {
                    if spread_face(kind, level, state, pos, d, toward) {
                        break;
                    }
                }
            }
            return true;
        }
    }
    false
}

/// `MultifaceBlock.getStateForPlacement`: `old` gains face `d` if it can.
fn multiface_state(kind: Multiface, old: Block, d: usize, against: Block) -> Option<Block> {
    if !cb::supports(against, d) {
        return None;
    }
    match cb::multiface_of(old) {
        Some((k, faces, wet)) if k == kind => (faces & (1 << d) == 0).then(|| cb::multiface(kind, faces | 1 << d, wet)),
        _ if air(old) || old == Block::WATER => Some(cb::multiface(kind, 1 << d, old == Block::WATER)),
        _ => None,
    }
}

/// `MultifaceSpreader.spreadFromFaceTowardDirection` with the default
/// config (same position, same plane, wrap around).
fn spread_face(kind: Multiface, level: &mut dyn Level, state: Block, pos: IVec3, from: usize, toward: usize) -> bool {
    if toward / 2 == from / 2 {
        return false;
    }
    let faces = cb::multiface_of(state).map_or(0, |m| m.1);
    if faces & (1 << from) == 0 || faces & (1 << toward) != 0 {
        return false;
    }
    let candidates = [
        (pos, toward),
        (pos + DIRECTIONS[toward], from),
        (pos + DIRECTIONS[toward] + DIRECTIONS[from], opposite(toward)),
    ];
    for (cell, face) in candidates {
        let existing = level.get(cell);
        let ok = air(existing) || cb::multiface_of(existing).is_some_and(|m| m.0 == kind) || existing == Block::WATER;
        if !ok {
            continue;
        }
        let against = level.get(cell + DIRECTIONS[face]);
        if let Some(s) = multiface_state(kind, existing, face, against) {
            level.set(cell, s);
            return true;
        }
    }
    false
}

/// `SculkPatchFeature.place` with the world generation spreader.
pub fn sculk_patch(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, origin: IVec3) -> bool {
    // `canSpreadFrom`.
    let start = level.get(origin);
    let sculky = start.canonical() == cb::SCULK || vein(start).is_some();
    if !sculky {
        if !(air(start) || start == Block::WATER) {
            return false;
        }
        if !DIRECTIONS.iter().any(|&d| {
            let b = level.get(origin + d);
            solid(b) && sturdy(b, IVec3::Y) && sturdy(b, IVec3::NEG_Y)
        }) {
            return false;
        }
    }
    let charges = num(cfg, "charge_count", 10);
    let amount = num(cfg, "amount_per_charge", 32);
    let attempts = num(cfg, "spread_attempts", 64);
    let spread_rounds = num(cfg, "spread_rounds", 1);
    let rounds = spread_rounds + num(cfg, "growth_rounds", 0);
    let mut s = Spreader { level, rng, origin };
    for round in 0..rounds {
        let mut cursors: Vec<Cursor> = Vec::new();
        for _ in 0..charges {
            let mut charge = amount;
            while charge > 0 {
                let c = charge.min(1000);
                if cursors.len() < 32 {
                    cursors.push(Cursor { pos: origin, charge: c, update_delay: 0, decay_delay: 1, facings: None });
                }
                charge -= c;
            }
        }
        let veins = round < spread_rounds;
        for _ in 0..attempts {
            let mut next = Vec::with_capacity(cursors.len());
            for mut c in cursors {
                let d = (c.pos - origin).abs();
                if d.x.max(d.y).max(d.z) > 1024 {
                    continue;
                }
                s.update(&mut c, veins);
                if c.charge > 0 {
                    next.push(c);
                }
            }
            cursors = next;
            if cursors.is_empty() {
                break;
            }
        }
    }
    true
}

/// World generation `SculkSpreader` constants: growth cost 50, no growth
/// within 1 block, charge decay 1 in 5, extra decay 1 in 10.
const GROWTH_SPAWN_COST: i32 = 50;
const NO_GROWTH_RADIUS: i32 = 1;
const CHARGE_DECAY_RATE: i32 = 5;
const ADDITIONAL_DECAY_RATE: i32 = 10;

#[derive(Clone, Copy)]
struct Cursor {
    pos: IVec3,
    charge: i32,
    update_delay: i32,
    decay_delay: i32,
    facings: Option<u8>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Behaviour {
    Default,
    Sculk,
    Vein,
}

fn behaviour(b: Block) -> Behaviour {
    if b.canonical() == cb::SCULK {
        Behaviour::Sculk
    } else if vein(b).is_some() {
        Behaviour::Vein
    } else {
        Behaviour::Default
    }
}

fn replaceable(b: Block) -> bool {
    in_tag("sculk_replaceable_world_gen", b)
}

struct Spreader<'l> {
    level: &'l mut dyn Level,
    rng: &'l mut Rng,
    origin: IVec3,
}

impl Spreader<'_> {
    fn get(&mut self, p: IVec3) -> Block {
        self.level.get(p)
    }

    /// `ChargeCursor.update` for the world generation spreader.
    fn update(&mut self, c: &mut Cursor, veins: bool) {
        if c.charge <= 0 {
            return;
        }
        if c.update_delay > 0 {
            c.update_delay -= 1;
            return;
        }
        let mut state = self.get(c.pos);
        let mut beh = behaviour(state);
        if veins && self.attempt_spread_vein(beh, c.pos, state, c.facings) {
            state = self.get(c.pos);
            beh = behaviour(state);
        }
        c.charge = self.attempt_use_charge(beh, c, veins);
        if c.charge <= 0 {
            self.on_discharged(beh, state, c.pos);
            return;
        }
        match self.valid_movement_pos(c.pos) {
            Some(to) => {
                self.on_discharged(beh, state, c.pos);
                c.pos = to;
                state = self.get(to);
            }
            None => {
                self.on_discharged(beh, state, c.pos);
                c.charge = 0;
                return;
            }
        }
        match behaviour(state) {
            Behaviour::Sculk => c.facings = Some(0),
            Behaviour::Vein => c.facings = vein(state).map(|(f, _)| f),
            Behaviour::Default => {}
        }
        c.decay_delay = if beh == Behaviour::Default { (c.decay_delay - 1).max(0) } else { 1 };
        c.update_delay = 1;
    }

    fn attempt_spread_vein(&mut self, beh: Behaviour, pos: IVec3, state: Block, facings: Option<u8>) -> bool {
        match (beh, facings) {
            (Behaviour::Default, None) => {
                let here = self.get(pos);
                self.spread_veins(here, pos, true) > 0
            }
            (Behaviour::Default, Some(f)) if f != 0 => {
                if !air(state) && !state.holds_water() {
                    return false;
                }
                self.regrow_vein(pos, state, f)
            }
            _ => self.spread_veins(state, pos, false) > 0,
        }
    }

    fn attempt_use_charge(&mut self, beh: Behaviour, c: &Cursor, veins: bool) -> i32 {
        let charge = c.charge;
        match beh {
            Behaviour::Default => {
                if c.decay_delay > 0 {
                    charge
                } else {
                    0
                }
            }
            Behaviour::Vein => {
                if veins && self.attempt_place_sculk(c.pos) {
                    charge - 1
                } else if self.rng.next_int(CHARGE_DECAY_RATE) == 0 {
                    (charge as f32 * 0.5).floor() as i32
                } else {
                    charge
                }
            }
            Behaviour::Sculk => {
                if charge == 0 || self.rng.next_int(CHARGE_DECAY_RATE) != 0 {
                    return charge;
                }
                let at = c.pos;
                let close = (at - self.origin).length_squared() < NO_GROWTH_RADIUS * NO_GROWTH_RADIUS;
                if !close && self.can_place_growth(at) {
                    if self.rng.next_int(GROWTH_SPAWN_COST) < charge {
                        let up = at + IVec3::Y;
                        let wet = self.get(up).holds_water();
                        // `getRandomGrowthState`: world generation
                        // shriekers can summon.
                        let growth = if self.rng.next_int(11) == 0 {
                            cb::sculk_shrieker(false, true, wet)
                        } else {
                            cb::sculk_sensor(Phase::Inactive, wet)
                        };
                        self.level.set(up, growth);
                    }
                    (charge - GROWTH_SPAWN_COST).max(0)
                } else if self.rng.next_int(ADDITIONAL_DECAY_RATE) != 0 {
                    charge
                } else {
                    charge - if close { 1 } else { decay_penalty(at, self.origin, charge) }
                }
            }
        }
    }

    fn can_place_growth(&mut self, at: IVec3) -> bool {
        let above = self.get(at + IVec3::Y);
        if !(air(above) || above == Block::WATER) {
            return false;
        }
        let mut found = 0;
        for x in -4..=4 {
            for y in 0..=2 {
                for z in -4..=4 {
                    let b = self.get(at + IVec3::new(x, y, z));
                    if cb::sensor_of(b).is_some() || cb::shrieker_of(b).is_some() {
                        found += 1;
                        if found > 2 {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    fn on_discharged(&mut self, beh: Behaviour, state: Block, pos: IVec3) {
        if beh != Behaviour::Vein {
            return;
        }
        let Some((mut faces, wet)) = vein(state) else { return };
        if self.get(pos) != state {
            return;
        }
        for (i, d) in DIRECTIONS.iter().enumerate() {
            if faces & (1 << i) != 0 && self.get(pos + *d).canonical() == cb::SCULK {
                faces &= !(1 << i);
            }
        }
        let next = if faces == 0 {
            if wet { Block::WATER } else { Block::AIR }
        } else {
            cb::multiface(Multiface::SculkVein, faces, wet)
        };
        if next != state {
            self.level.set(pos, next);
        }
    }

    fn attempt_place_sculk(&mut self, pos: IVec3) -> bool {
        let state = self.get(pos);
        let Some((faces, _)) = vein(state) else { return false };
        let mut order = [0usize, 1, 2, 3, 4, 5];
        self.rng.shuffle(&mut order);
        for support in order {
            if faces & (1 << support) == 0 {
                continue;
            }
            let at = pos + DIRECTIONS[support];
            if !replaceable(self.get(at)) {
                continue;
            }
            self.level.set(at, cb::SCULK);
            self.spread_veins(cb::SCULK, at, false);
            let skip = opposite(support);
            for (i, d) in DIRECTIONS.iter().enumerate() {
                if i == skip {
                    continue;
                }
                let q = at + *d;
                let b = self.get(q);
                if vein(b).is_some() {
                    self.on_discharged(Behaviour::Vein, b, q);
                }
            }
            return true;
        }
        false
    }

    fn has_substrate_access(&mut self, state: Block, pos: IVec3) -> bool {
        let Some((faces, _)) = vein(state) else { return false };
        (0..6).any(|i| faces & (1 << i) != 0 && replaceable(self.get(pos + DIRECTIONS[i])))
    }

    /// `getValidMovementPos` with world generation's 12-block reach.
    fn valid_movement_pos(&mut self, pos: IVec3) -> Option<IVec3> {
        let mut offsets: Vec<IVec3> = Vec::with_capacity(18);
        for x in -1..=1 {
            for y in -1..=1 {
                for z in -1..=1 {
                    if (x == 0 || y == 0 || z == 0) && (x, y, z) != (0, 0, 0) {
                        offsets.push(IVec3::new(x, y, z));
                    }
                }
            }
        }
        self.rng.shuffle(&mut offsets);
        let mut found = None;
        for o in offsets {
            let n = pos + o;
            let d = n - self.origin;
            if d.x * d.x + d.z * d.z > 144 {
                continue;
            }
            let b = self.get(n);
            if behaviour(b) == Behaviour::Default || !self.movement_unobstructed(pos, n) {
                continue;
            }
            found = Some(n);
            if self.has_substrate_access(b, n) {
                break;
            }
        }
        found
    }

    fn movement_unobstructed(&mut self, from: IVec3, to: IVec3) -> bool {
        let d = to - from;
        if d.abs().element_sum() == 1 {
            return true;
        }
        let x = if d.x < 0 { IVec3::NEG_X } else { IVec3::X };
        let y = if d.y < 0 { IVec3::NEG_Y } else { IVec3::Y };
        let z = if d.z < 0 { IVec3::NEG_Z } else { IVec3::Z };
        let mut open = |dir: IVec3| {
            let b = self.get(from + dir);
            !sturdy(b, -dir)
        };
        if d.x == 0 {
            open(y) || open(z)
        } else if d.y == 0 {
            open(x) || open(z)
        } else {
            open(x) || open(y)
        }
    }

    /// `MultifaceSpreader.spreadAll` with the sculk vein's spreader.
    #[allow(clippy::needless_range_loop)]
    fn spread_veins(&mut self, state: Block, pos: IVec3, same_cell: bool) -> u32 {
        let (faces, other) = match vein(state) {
            Some((f, _)) => (f, false),
            None => (0, true),
        };
        let mut grown = 0;
        for from in 0..6 {
            if !other && faces & (1 << from) == 0 {
                continue;
            }
            for toward in 0..6 {
                if toward / 2 == from / 2 || (!other && faces & (1 << toward) != 0) {
                    continue;
                }
                let candidates = [
                    (pos, toward),
                    (pos + DIRECTIONS[toward], from),
                    (pos + DIRECTIONS[toward] + DIRECTIONS[from], opposite(toward)),
                ];
                let n = if same_cell { 1 } else { 3 };
                for &(cell, face) in &candidates[..n] {
                    if self.vein_can_spread_into(pos, cell, face) {
                        if self.place_vein_face(cell, face) {
                            grown += 1;
                        }
                        break;
                    }
                }
            }
        }
        grown
    }

    fn vein_can_spread_into(&mut self, source: IVec3, cell: IVec3, face: usize) -> bool {
        let existing = self.get(cell);
        let against = self.get(cell + DIRECTIONS[face]);
        if against.canonical() == cb::SCULK || cb::catalyst_bloom(against).is_some() {
            return false;
        }
        if (cell - source).abs().element_sum() == 2 {
            let n = self.get(source + DIRECTIONS[opposite(face)]);
            if sturdy(n, DIRECTIONS[face]) {
                return false;
            }
        }
        if existing == Block::LAVA || existing.is_fire() {
            return false;
        }
        let v = vein(existing);
        if !(existing.is_replaceable() || air(existing) || v.is_some() || existing == Block::WATER) {
            return false;
        }
        v.is_none_or(|(f, _)| f & (1 << face) == 0) && cb::supports(against, face)
    }

    fn place_vein_face(&mut self, cell: IVec3, face: usize) -> bool {
        let old = self.get(cell);
        let (faces, wet) = match vein(old) {
            Some((f, wet)) => (f, wet),
            None => (0, old == Block::WATER),
        };
        self.level.set(cell, cb::multiface(Multiface::SculkVein, faces | 1 << face, wet));
        true
    }

    fn regrow_vein(&mut self, pos: IVec3, existing: Block, faces: u8) -> bool {
        let mut kept = 0u8;
        for (i, &d) in DIRECTIONS.iter().enumerate() {
            if faces & (1 << i) != 0 && cb::supports(self.get(pos + d), i) {
                kept |= 1 << i;
            }
        }
        if kept == 0 {
            return false;
        }
        self.level.set(pos, cb::multiface(Multiface::SculkVein, kept, existing.holds_water()));
        true
    }
}

fn decay_penalty(at: IVec3, origin: IVec3, charge: i32) -> i32 {
    let outer = ((at - origin).length_squared() as f32).sqrt() - NO_GROWTH_RADIUS as f32;
    let reach = ((24 - NO_GROWTH_RADIUS) * (24 - NO_GROWTH_RADIUS)) as f32;
    let factor = (outer * outer / reach).min(1.0);
    ((charge as f32 * factor * 0.5) as i32).max(1)
}

// --- dripstone ---------------------------------------------------------

fn empty_or_water(b: Block) -> bool {
    air(b) || b == Block::WATER
}

fn empty_water_or_lava(b: Block) -> bool {
    air(b) || b == Block::WATER || b == Block::LAVA
}

/// `SpeleothemUtils.isBase`.
fn is_base(b: Block, base: Block, replaceable: &Value) -> bool {
    super::norm(b) == super::norm(base) || in_set(replaceable, b)
}

/// `Column.scan`: `(floor, ceiling)` around `p`, or `None` where `p`
/// isn't inside the column.
fn column_scan(
    level: &mut dyn Level,
    p: IVec3,
    range: i32,
    inside: &dyn Fn(Block) -> bool,
    edge: &dyn Fn(Block) -> bool,
) -> Option<(Option<i32>, Option<i32>)> {
    if !inside(level.get(p)) {
        return None;
    }
    let mut scan = |dir: i32| {
        let mut y = p.y;
        let mut i = 1;
        while i < range && inside(level.get(IVec3::new(p.x, y, p.z))) {
            y += dir;
            i += 1;
        }
        edge(level.get(IVec3::new(p.x, y, p.z))).then_some(y)
    };
    let ceiling = scan(1);
    let floor = scan(-1);
    Some((floor, ceiling))
}

/// A speleothem feature's `pointed_block`: pointed dripstone, or (R7c)
/// the sulfur caves' sulfur spike; pointing down or up, its thickness and
/// whether it holds water.
type Pointed = fn(bool, Thickness, bool) -> Block;

/// `None` for a pointed block this build doesn't have (v1.9 Track 5: the
/// icicle until Track 2's block is in), so the feature places nothing.
fn pointed_of(cfg: &Value) -> Option<Pointed> {
    match cfg["pointed_block"].as_str().map(|s| s.trim_start_matches("minecraft:")) {
        Some("sulfur_spike") => Some(crate::world::gen5_blocks::spike),
        Some("icicle") => icicle_pointed(),
        _ => Some(|down, t, wet| ob::pointed_dripstone(down, t).with_water(wet)),
    }
}

/// v1.9 Track 5: Java 26.4's icicle as a pointed block (Track 2's block).
fn icicle_pointed() -> Option<Pointed> {
    None
}

/// Whether `b` is a pointed block of either kind.
fn is_pointed(b: Block) -> bool {
    ob::dripstone_of(b).is_some() || crate::world::gen5_blocks::spike_of(b.canonical()).is_some()
}

/// `SpeleothemUtils.growSpeleothem`; `attach` is 26.4's `set_attached`
/// base block transformer, which marks the column's first block (the one
/// against its base) `attached`.
#[allow(clippy::too_many_arguments)]
fn grow_speleothem(
    level: &mut dyn Level,
    start: IVec3,
    down: bool,
    height: i32,
    merged: bool,
    base: Block,
    replaceable: &Value,
    point: Pointed,
    attach: bool,
) {
    let tip = if down { IVec3::NEG_Y } else { IVec3::Y };
    if !is_base(level.get(start - tip), base, replaceable) {
        return;
    }
    let mut column: Vec<Thickness> = Vec::new();
    if height >= 3 {
        column.push(Thickness::Base);
        for _ in 0..height - 3 {
            column.push(Thickness::Middle);
        }
    }
    if height >= 2 {
        column.push(Thickness::Frustum);
    }
    if height >= 1 {
        column.push(if merged { Thickness::TipMerge } else { Thickness::Tip });
    }
    let mut pos = start;
    for (i, t) in column.into_iter().enumerate() {
        let wet = level.get(pos).holds_water();
        let b = point(down, t, wet);
        level.set(pos, if attach && i == 0 { attached(b) } else { b });
        pos += tip;
    }
}

/// `BaseBlockTransformer.SET_ATTACHED`: `trySetValue(ATTACHED, true)`, which
/// leaves a block without the property as it is.
fn attached(b: Block) -> Block {
    icicle_attached(b).unwrap_or(b)
}

/// v1.9 Track 5: the icicle with `attached` set, for an icicle (Track 2's
/// block). `None` for anything else.
fn icicle_attached(b: Block) -> Option<Block> {
    let _ = b;
    None
}

fn place_base_if_possible(level: &mut dyn Level, p: IVec3, base: Block, replaceable: &Value) -> bool {
    if in_set(replaceable, level.get(p)) {
        level.set(p, base);
        true
    } else {
        false
    }
}

/// `SpeleothemFeature.place` (`pointed_dripstone`'s entries).
pub fn speleothem(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, origin: IVec3) -> bool {
    let base = super::state(&cfg["base_block"]).unwrap_or(ob::DRIPSTONE_BLOCK);
    let replaceable = &cfg["replaceable_blocks"];
    let above = is_base(level.get(origin + IVec3::Y), base, replaceable);
    let below = is_base(level.get(origin - IVec3::Y), base, replaceable);
    let down = match (above, below) {
        (true, true) => rng.next_bool(),
        (true, false) => true,
        (false, true) => false,
        _ => return false,
    };
    let tip = if down { IVec3::NEG_Y } else { IVec3::Y };
    let root = origin - tip;
    // `createPatchOfBaseBlocks`.
    place_base_if_possible(level, root, base, replaceable);
    let (spread, r2, r3) = (
        fnum(cfg, "chance_of_directional_spread", 0.7),
        fnum(cfg, "chance_of_spread_radius2", 0.5),
        fnum(cfg, "chance_of_spread_radius3", 0.5),
    );
    for d in HORIZONTAL {
        if rng.next_float() > spread {
            continue;
        }
        let p1 = root + d;
        place_base_if_possible(level, p1, base, replaceable);
        if rng.next_float() > r2 {
            continue;
        }
        let p2 = p1 + DIRECTIONS[rng.next_int(6) as usize];
        place_base_if_possible(level, p2, base, replaceable);
        if rng.next_float() > r3 {
            continue;
        }
        let p3 = p2 + DIRECTIONS[rng.next_int(6) as usize];
        place_base_if_possible(level, p3, base, replaceable);
    }
    let taller = fnum(cfg, "chance_of_taller_generation", 0.2);
    let height = if rng.next_float() < taller && empty_or_water(level.get(origin + tip)) { 2 } else { 1 };
    let Some(point) = pointed_of(cfg) else { return false };
    grow_speleothem(level, origin, down, height, false, base, replaceable, point, false);
    true
}

/// `Mth.clampedMap`.
fn clamped_map(v: f64, from_lo: f64, from_hi: f64, to_lo: f64, to_hi: f64) -> f64 {
    let t = ((v - from_lo) / (from_hi - from_lo)).clamp(0.0, 1.0);
    to_lo + t * (to_hi - to_lo)
}

/// `SpeleothemClusterFeature.place` (`dripstone_cluster`, and Java 26.4's
/// `icicle_cluster` with its `placement_options`).
pub fn speleothem_cluster(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, origin: IVec3) -> bool {
    if !empty_or_water(level.get(origin)) {
        return false;
    }
    let Some(point) = pointed_of(cfg) else { return false };
    // 26.4's `placement_options` (the default: floor and ceiling, no
    // transformer, water allowed).
    let options = &cfg["placement_options"];
    let mode = options["placement_mode"].as_str().unwrap_or("floor_and_ceiling");
    let (floors, ceilings, both) = (mode != "ceiling_only", mode != "floor_only", mode == "floor_and_ceiling");
    let allow_water = options["allow_water_placement"].as_bool().unwrap_or(true);
    let attach = options["base_block_transformer"].as_str() == Some("set_attached");
    let can_place = move |b: Block| if allow_water { empty_or_water(b) } else { air(b) };
    // Generation 11 clamps each speleothem to the free cells before it.
    let available = level.generation() >= crate::world::terrain::Generation::V11;
    let base = super::state(&cfg["base_block"]).unwrap_or(ob::DRIPSTONE_BLOCK);
    let replaceable = &cfg["replaceable_blocks"];
    let height = int(&cfg["height"], rng);
    let wetness = float(&cfg["wetness"], rng);
    let density = float(&cfg["density"], rng);
    let xr = int(&cfg["radius"], rng);
    let zr = int(&cfg["radius"], rng);
    let search = num(cfg, "floor_to_ceiling_search_range", 12);
    let max_diff = num(cfg, "max_stalagmite_stalactite_height_diff", 1);
    let deviation = num(cfg, "height_deviation", 3) as f32;
    let at_max = fnum(cfg, "chance_of_speleothem_at_max_distance_from_center", 0.1);
    let edge_reach = num(cfg, "max_distance_from_edge_affecting_chance_of_speleothem", 3);
    let centre_reach = num(cfg, "max_distance_from_center_affecting_height_bias", 8);
    let spel_height = |rng: &mut Rng, dx: i32, dz: i32, max: i32| -> i32 {
        if rng.next_float() > density {
            return 0;
        }
        let d = dx.abs() + dz.abs();
        let mean = clamped_map(f64::from(d), 0.0, f64::from(centre_reach), f64::from(max) / 2.0, 0.0) as f32;
        // `ClampedNormalFloat.sample(random, mean, deviation, 0, max)`.
        let n = mean + rng.gaussian() as f32 * deviation;
        n.clamp(0.0, max as f32) as i32
    };
    for dx in -xr..=xr {
        for dz in -zr..=zr {
            let edge = (xr - dx.abs()).min(zr - dz.abs());
            let chance = clamped_map(f64::from(edge), 0.0, f64::from(edge_reach), f64::from(at_max), 1.0);
            let pos = origin + IVec3::new(dx, 0, dz);
            let Some((scanned_floor, scanned_ceiling)) =
                column_scan(level, pos, search, &can_place, &|b| !empty_or_water(b))
            else {
                continue;
            };
            // `filterPlacementColumn` and `getMaxHeightForThisColumn`.
            let base_floor = scanned_floor.filter(|_| floors);
            let ceiling = scanned_ceiling.filter(|_| ceilings);
            let column_max = match (scanned_ceiling, scanned_floor) {
                (Some(c), Some(f)) if !both => height.min(c - f - 1),
                _ => height,
            };
            if ceiling.is_none() && base_floor.is_none() {
                continue;
            }
            let want_pool = rng.next_float() < wetness;
            let mut floor = base_floor;
            if want_pool
                && let Some(f) = base_floor
                && can_place_pool(level, IVec3::new(pos.x, f, pos.z), base)
            {
                floor = Some(f - 1);
                level.set(IVec3::new(pos.x, f, pos.z), Block::WATER);
            }
            let thickness = &cfg["speleothem_block_layer_thickness"];
            let want_stalactite = rng.unit() < chance;
            let stalactite = match ceiling {
                Some(c) if want_stalactite && level.get(IVec3::new(pos.x, c, pos.z)) != Block::LAVA => {
                    let t = int(thickness, rng);
                    replace_with_base(level, IVec3::new(pos.x, c, pos.z), t, IVec3::Y, base, replaceable);
                    let max = match floor {
                        Some(f) if both => height.min(c - f),
                        _ => column_max,
                    };
                    spel_height(rng, dx, dz, max)
                }
                _ => 0,
            };
            let want_stalagmite = rng.unit() < chance;
            let stalagmite = match floor {
                Some(f) if want_stalagmite && level.get(IVec3::new(pos.x, f, pos.z)) != Block::LAVA => {
                    let t = int(thickness, rng);
                    replace_with_base(level, IVec3::new(pos.x, f, pos.z), t, IVec3::NEG_Y, base, replaceable);
                    if ceiling.is_some() {
                        0.max(stalactite + rng.between(-max_diff, max_diff))
                    } else {
                        spel_height(rng, dx, dz, column_max)
                    }
                }
                _ => 0,
            };
            let (actual_tite, actual_mite) = match (ceiling, floor) {
                (Some(c), Some(f)) if c - stalactite <= f + stalagmite => {
                    let lowest = (c - stalactite).max(f + 1);
                    let highest = (f + stalagmite).min(c - 1);
                    let bottom = rng.between(lowest, highest + 1);
                    (c - bottom, bottom - 1 - f)
                }
                _ => (stalactite, stalagmite),
            };
            // `getAvailableSpeleothemHeight` (26.4).
            let free = |level: &mut dyn Level, start: IVec3, dir: IVec3, want: i32| {
                let mut n = 0;
                while n < want && can_place(level.get(start + dir * n)) {
                    n += 1;
                }
                n
            };
            let actual_tite = match ceiling {
                Some(c) if available => free(level, IVec3::new(pos.x, c - 1, pos.z), IVec3::NEG_Y, actual_tite),
                _ => actual_tite,
            };
            let actual_mite = match floor {
                Some(f) if available => free(level, IVec3::new(pos.x, f + 1, pos.z), IVec3::Y, actual_mite),
                _ => actual_mite,
            };
            let column_height = match (ceiling, floor) {
                (Some(c), Some(f)) => Some(c - f - 1),
                _ => None,
            };
            let merge = rng.next_bool()
                && actual_tite > 0
                && actual_mite > 0
                && column_height == Some(actual_tite + actual_mite);
            if let Some(c) = ceiling {
                grow_speleothem(
                    level,
                    IVec3::new(pos.x, c - 1, pos.z),
                    true,
                    actual_tite,
                    merge,
                    base,
                    replaceable,
                    point,
                    attach,
                );
            }
            if let Some(f) = floor {
                grow_speleothem(
                    level,
                    IVec3::new(pos.x, f + 1, pos.z),
                    false,
                    actual_mite,
                    merge,
                    base,
                    replaceable,
                    point,
                    attach,
                );
            }
        }
    }
    true
}

fn can_place_pool(level: &mut dyn Level, p: IVec3, base: Block) -> bool {
    let b = level.get(p);
    if b == Block::WATER || super::norm(b) == super::norm(base) || is_pointed(b) {
        return false;
    }
    if level.get(p + IVec3::Y).holds_water() {
        return false;
    }
    let adjacent_ok = |b: Block| in_tag("base_stone_overworld", b) || b.holds_water();
    HORIZONTAL.iter().all(|&d| {
        let n = level.get(p + d);
        adjacent_ok(n)
    }) && adjacent_ok(level.get(p - IVec3::Y))
}

fn replace_with_base(level: &mut dyn Level, first: IVec3, count: i32, dir: IVec3, base: Block, replaceable: &Value) {
    let mut p = first;
    for _ in 0..count {
        if !place_base_if_possible(level, p, base, replaceable) {
            return;
        }
        p += dir;
    }
}

/// `SpeleothemUtils.getSpeleothemHeight`.
fn spel_profile(distance: f64, radius: f64, scale: f64, bluntness: f64) -> f64 {
    let d = distance.max(bluntness);
    let r = d / radius * 0.384;
    let part1 = 0.75 * r.powf(1.333_333_333_333_333_3);
    let part2 = r.powf(0.666_666_666_666_666_6);
    let part3 = 0.333_333_333_333_333_3 * r.ln();
    let h = (scale * (part1 - part2 - part3)).max(0.0);
    h / 0.384 * radius
}

struct Large {
    /// The `base_block` it is built of (26.4; dripstone blocks before).
    base: Block,
    root: IVec3,
    up: bool,
    radius: i32,
    bluntness: f64,
    scale: f64,
}

impl Large {
    fn height_at(&self, r: f32) -> i32 {
        spel_profile(f64::from(r), f64::from(self.radius), self.scale, self.bluntness) as i32
    }
}

struct Wind {
    origin_y: i32,
    speed: Option<(f64, f64)>,
    max: i32,
}

impl Wind {
    fn offset(&self, p: IVec3) -> IVec3 {
        let Some((sx, sz)) = self.speed else { return p };
        let dy = f64::from(self.origin_y - p.y);
        let dx = ((sx * dy).floor() as i32).clamp(-self.max, self.max);
        let dz = ((sz * dy).floor() as i32).clamp(-self.max, self.max);
        p + IVec3::new(dx, 0, dz)
    }
}

/// `LargeDripstoneFeature.place`, and Java 26.4's `LargeSpeleothemFeature`
/// (the same with a `base_block`: the ice caves' `large_icicle` in packed
/// ice).
pub fn large_dripstone(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, origin: IVec3) -> bool {
    if !empty_or_water(level.get(origin)) {
        return false;
    }
    let base = match cfg.get("base_block") {
        Some(b) => match super::state(b) {
            Some(b) => b,
            None => return false,
        },
        None => ob::DRIPSTONE_BLOCK,
    };
    let replaceable = &cfg["replaceable_blocks"];
    let search = num(cfg, "floor_to_ceiling_search_range", 30);
    let edge = |b: Block| is_base(b, base, replaceable) || b == Block::LAVA;
    let Some((Some(floor), Some(ceiling))) = column_scan(level, origin, search, &empty_or_water, &edge) else {
        return false;
    };
    let height = ceiling - floor - 1;
    if height < 4 {
        return false;
    }
    // `column_radius` is a clamped uniform: its bounds are the clamp's.
    let cr = &cfg["column_radius"];
    let (lo, hi) = (num(cr, "min_inclusive", 3), num(cr, "max_inclusive", 16));
    let ratio = fnum(cfg, "max_column_radius_to_cave_height_ratio", 0.33);
    let max_radius = ((height as f32 * ratio) as i32).clamp(lo, hi);
    let radius = rng.between(lo, max_radius);
    let mut tite = Large {
        base,
        root: IVec3::new(origin.x, ceiling - 1, origin.z),
        up: false,
        radius,
        bluntness: f64::from(float(&cfg["stalactite_bluntness"], rng)),
        scale: f64::from(float(&cfg["height_scale"], rng)),
    };
    let mut mite = Large {
        base,
        root: IVec3::new(origin.x, floor + 1, origin.z),
        up: true,
        radius,
        bluntness: f64::from(float(&cfg["stalagmite_bluntness"], rng)),
        scale: f64::from(float(&cfg["height_scale"], rng)),
    };
    let (min_r, min_b) = (num(cfg, "min_radius_for_wind", 4), f64::from(fnum(cfg, "min_bluntness_for_wind", 0.6)));
    let windy = |l: &Large| l.radius >= min_r && l.bluntness >= min_b;
    let wind = if windy(&tite) && windy(&mite) {
        let speed = float(&cfg["wind_speed"], rng);
        let dir = rng.next_float() * std::f32::consts::PI;
        Wind {
            origin_y: origin.y,
            speed: Some((f64::from(dir.cos() * speed), f64::from(dir.sin() * speed))),
            max: 16 - radius,
        }
    } else {
        Wind { origin_y: 0, speed: None, max: 0 }
    };
    let tite_ok = embed(level, &mut tite, &wind);
    let mite_ok = embed(level, &mut mite, &wind);
    if tite_ok {
        place_large(level, rng, &tite, &wind);
    }
    if mite_ok {
        place_large(level, rng, &mite, &wind);
    }
    true
}

/// `moveBackUntilBaseIsInsideStoneAndShrinkRadiusIfNecessary`.
fn embed(level: &mut dyn Level, l: &mut Large, wind: &Wind) -> bool {
    while l.radius > 1 {
        let mut root = l.root;
        let tries = 10.min(l.height_at(0.0));
        for _ in 0..tries {
            if level.get(root) == Block::LAVA {
                return false;
            }
            if circle_embedded(level, wind.offset(root), l.radius) {
                l.root = root;
                return true;
            }
            root += if l.up { IVec3::NEG_Y } else { IVec3::Y };
        }
        l.radius /= 2;
    }
    false
}

/// `isCircleMostlyEmbeddedInStone`.
fn circle_embedded(level: &mut dyn Level, centre: IVec3, r: i32) -> bool {
    if empty_water_or_lava(level.get(centre)) {
        return false;
    }
    let step = 6.0 / r as f32;
    let mut angle = 0.0f32;
    while angle < std::f32::consts::TAU {
        let dx = (angle.cos() * r as f32) as i32;
        let dz = (angle.sin() * r as f32) as i32;
        if empty_water_or_lava(level.get(centre + IVec3::new(dx, 0, dz))) {
            return false;
        }
        angle += step;
    }
    true
}

fn place_large(level: &mut dyn Level, rng: &mut Rng, l: &Large, wind: &Wind) {
    for dx in -l.radius..=l.radius {
        for dz in -l.radius..=l.radius {
            let r = ((dx * dx + dz * dz) as f32).sqrt();
            if r > l.radius as f32 {
                continue;
            }
            let mut height = l.height_at(r);
            if height <= 0 {
                continue;
            }
            if rng.next_float() < 0.2 {
                height = (height as f32 * (0.8 + rng.next_float() * 0.2)) as i32;
            }
            let mut pos = l.root + IVec3::new(dx, 0, dz);
            let mut out_of_stone = false;
            let max_y = if l.up { level.heightmap("WORLD_SURFACE_WG", pos.x, pos.z) } else { i32::MAX };
            let mut i = 0;
            while i < height && pos.y < max_y {
                let at = wind.offset(pos);
                let b = level.get(at);
                if empty_water_or_lava(b) {
                    out_of_stone = true;
                    level.set(at, l.base);
                } else if out_of_stone && in_tag("base_stone_overworld", b) {
                    break;
                }
                pos += if l.up { IVec3::Y } else { IVec3::NEG_Y };
                i += 1;
            }
        }
    }
}
