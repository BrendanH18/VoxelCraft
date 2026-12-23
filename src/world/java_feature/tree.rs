//! Java 26.3's `TreeFeature` (R7b, GEN-03): the trunk placers (straight,
//! forking, giant, mega jungle, dark oak, fancy, bending, upwards
//! branching, cherry), foliage placers (blob, bush, fancy, spruce, pine,
//! mega pine, acacia, jungle, dark oak, random spread, cherry), the
//! mangrove root placer, the two- and three-layer feature sizes and the
//! decorators (beehive, cocoa, trunk and leaf vines, alter ground, attached
//! to leaves, place on ground, creaking heart, pale moss), and the huge red
//! and brown mushrooms (`HugeRedMushroomFeature`, `HugeBrownMushroomFeature`).
//!
//! Each runs from its configured feature's JSON. Blocks go into the
//! [`Level`] as Java's setters write them, so later steps see earlier ones
//! (the foliage sees the trunk, the decorators the leaves).

use glam::IVec3;
use rustc_hash::FxHashSet;
use serde_json::Value;

use super::{HORIZONTAL, JavaRandom, Level, air, bare, facing, in_set, in_tag, int, provide, provide_state, sturdy};
use crate::world::block::{Block, Facing};
use crate::world::overworld_blocks as ob;
use crate::world::structure::Rng;

/// What a tree placed, by Java's setters, without repeats, in order.
#[derive(Default, Debug)]
pub struct Grown {
    pub roots: Vec<IVec3>,
    /// The trunk setter's blocks: logs and the block under the trunk.
    pub logs: Vec<IVec3>,
    pub leaves: Vec<IVec3>,
    pub decorations: Vec<IVec3>,
}

/// One foliage attachment (`FoliagePlacer.FoliageAttachment`).
#[derive(Clone, Copy, Debug)]
struct Attachment {
    pos: IVec3,
    radius_offset: i32,
    height_offset: i32,
    double: bool,
}

impl Attachment {
    fn new(pos: IVec3, radius_offset: i32, double: bool) -> Self {
        Self { pos, radius_offset, height_offset: 0, double }
    }
}

/// Runs a placed feature nested in a decorator (`PaleMossDecorator`'s
/// ground patch): the configured feature and its origin.
pub type Nested<'a> = &'a mut dyn FnMut(&Value, &mut dyn Level, &mut Rng, IVec3) -> bool;

struct Tree<'a, 'l> {
    cfg: &'a Value,
    level: &'l mut dyn Level,
    rng: &'l mut Rng,
    out: Grown,
    seen_roots: FxHashSet<IVec3>,
    seen_logs: FxHashSet<IVec3>,
    seen_leaves: FxHashSet<IVec3>,
    seen_decor: FxHashSet<IVec3>,
}

fn ty(v: &Value) -> &str {
    bare(v["type"].as_str().unwrap_or(""))
}

fn num(v: &Value, k: &str, default: i64) -> i32 {
    v.get(k).and_then(Value::as_i64).unwrap_or(default) as i32
}

fn fnum(v: &Value, k: &str, default: f64) -> f32 {
    v.get(k).and_then(Value::as_f64).unwrap_or(default) as f32
}

/// Places the tree `cfg` (a `tree` configured feature) with its trunk's
/// foot at `origin`, the block over the soil. `None` where Java's
/// `TreeFeature.place` returns false.
pub fn place(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, origin: IVec3, nested: Nested) -> Option<Grown> {
    let mut t = Tree {
        cfg,
        level,
        rng,
        out: Grown::default(),
        seen_roots: FxHashSet::default(),
        seen_logs: FxHashSet::default(),
        seen_leaves: FxHashSet::default(),
        seen_decor: FxHashSet::default(),
    };
    if !t.do_place(origin) || (t.out.logs.is_empty() && t.out.leaves.is_empty()) {
        return None;
    }
    t.decorate(&cfg["decorators"], nested);
    Some(t.out)
}

/// v1.14 Track 14: `FallenTreeFeature.place`: a stump at `origin` and beside
/// it the trunk, lying where there is room and ground for all of it.
pub fn fallen(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, origin: IVec3) {
    let mut t = Tree {
        cfg,
        level,
        rng,
        out: Grown::default(),
        seen_roots: FxHashSet::default(),
        seen_logs: FxHashSet::default(),
        seen_leaves: FxHashSet::default(),
        seen_decor: FxHashSet::default(),
    };
    t.lying_log(origin, IVec3::Y);
    t.decorate(&cfg["stump_decorators"], &mut |_, _, _, _| false);
    let dir = HORIZONTAL[t.rng.next_int(4) as usize];
    let length = int(&cfg["log_length"], t.rng) - 2;
    let mut start = origin + dir * (2 + t.rng.next_int(2)) + IVec3::Y;
    let on_ground = |t: &mut Tree, p: IVec3| sturdy(t.level.get(p - IVec3::Y), IVec3::Y);
    for _ in 0..6 {
        if t.valid_tree_pos(start) && on_ground(&mut t, start) {
            break;
        }
        start.y -= 1;
    }
    let mut gap = 0;
    for i in 0..length {
        let p = start + dir * i;
        if !t.valid_tree_pos(p) {
            return;
        }
        gap = if on_ground(&mut t, p) { 0 } else { gap + 1 };
        if gap > 2 {
            return;
        }
    }
    // The stump is no log of the trunk's decorators.
    t.out.logs.clear();
    for i in 0..length {
        t.lying_log(start + dir * i, dir);
    }
    t.decorate(&cfg["log_decorators"], &mut |_, _, _, _| false);
}

impl<'a> Tree<'a, '_> {
    // --- setters and tests -------------------------------------------------

    fn root(&mut self, p: IVec3, b: Block) {
        if self.seen_roots.insert(p) {
            self.out.roots.push(p);
        }
        self.level.set(p, b);
    }

    fn trunk(&mut self, p: IVec3, b: Block) {
        if self.seen_logs.insert(p) {
            self.out.logs.push(p);
        }
        self.level.set(p, b);
    }

    fn leaf(&mut self, p: IVec3, b: Block) {
        if self.seen_leaves.insert(p) {
            self.out.leaves.push(p);
        }
        self.level.set(p, b);
    }

    fn decoration(&mut self, p: IVec3, b: Block) {
        if self.seen_decor.insert(p) {
            self.out.decorations.push(p);
        }
        self.level.set(p, b);
    }

    /// `TreeFeature.validTreePos`.
    fn valid_tree_pos(&mut self, p: IVec3) -> bool {
        let b = self.level.get(p);
        air(b) || in_tag("replaceable_by_trees", b)
    }

    /// The trunk placer's `validTreePos` (the upwards branching placer also
    /// grows through `can_grow_through`).
    fn trunk_valid(&mut self, p: IVec3) -> bool {
        if self.valid_tree_pos(p) {
            return true;
        }
        let cfg: &'a Value = self.cfg;
        let tp = &cfg["trunk_placer"];
        ty(tp) == "upwards_branching_trunk_placer" && {
            let b = self.level.get(p);
            in_set(&tp["can_grow_through"], b)
        }
    }

    /// `TrunkPlacer.isFree`.
    fn is_free(&mut self, p: IVec3) -> bool {
        self.trunk_valid(p) || {
            let b = self.level.get(p);
            in_tag("logs", b)
        }
    }

    /// `TrunkPlacer.placeLog` with an axis (0 y, 1 x, 2 z).
    fn place_log(&mut self, p: IVec3, axis: u8) -> bool {
        if !self.trunk_valid(p) {
            return false;
        }
        let cfg: &'a Value = self.cfg;
        let b = provide_state(&cfg["trunk_provider"], self.level, self.rng, p);
        let b = match axis {
            1 => crate::world::wood::axis_placed(b, IVec3::X).unwrap_or(b),
            2 => crate::world::wood::axis_placed(b, IVec3::Z).unwrap_or(b),
            _ => b,
        };
        self.trunk(p, b);
        true
    }

    /// `FallenTreeFeature.placeLogBlock`, with its grain along `axis`.
    fn lying_log(&mut self, p: IVec3, axis: IVec3) {
        let cfg: &'a Value = self.cfg;
        let b = provide_state(&cfg["trunk_provider"], self.level, self.rng, p);
        self.trunk(p, crate::world::wood::axis_placed(b, axis.abs()).unwrap_or(b));
    }

    fn place_log_if_free(&mut self, p: IVec3) {
        if self.is_free(p) {
            self.place_log(p, 0);
        }
    }

    /// `TrunkPlacer.placeBelowTrunkBlock`.
    fn below_trunk(&mut self, p: IVec3) {
        let cfg: &'a Value = self.cfg;
        if let Some(b) = provide(&cfg["below_trunk_provider"], self.level, self.rng, p) {
            self.trunk(p, b);
        }
    }

    /// `FoliagePlacer.tryPlaceLeaf`.
    fn try_leaf(&mut self, p: IVec3) -> bool {
        if !self.valid_tree_pos(p) {
            return false;
        }
        let here = self.level.get(p);
        let cfg: &'a Value = self.cfg;
        let b = provide_state(&cfg["foliage_provider"], self.level, self.rng, p);
        let b = if b.waterloggable() { b.with_water(super::water_source(here)) } else { b };
        self.leaf(p, b);
        true
    }

    // --- TreeFeature.doPlace ----------------------------------------------

    fn do_place(&mut self, origin: IVec3) -> bool {
        let cfg: &'a Value = self.cfg;
        let tp = &cfg["trunk_placer"];
        let fp = &cfg["foliage_placer"];
        let tree_height = num(tp, "base_height", 0)
            + self.rng.next_int(num(tp, "height_rand_a", 0) + 1)
            + self.rng.next_int(num(tp, "height_rand_b", 0) + 1);
        let foliage_height = self.foliage_height(fp, tree_height);
        let trunk_height = tree_height - foliage_height;
        let leaf_radius = self.foliage_radius(fp, trunk_height);
        let rp = cfg.get("root_placer").filter(|v| !v.is_null());
        let trunk_origin = match rp {
            Some(rp) => origin + IVec3::Y * int(&rp["trunk_offset_y"], self.rng),
            None => origin,
        };
        let min_y = origin.y.min(trunk_origin.y);
        let max_y = origin.y.max(trunk_origin.y) + tree_height + 1;
        if min_y < crate::world::chunk::WORLD_MIN_Y + 1 || max_y > crate::world::chunk::WORLD_MAX_Y {
            return false;
        }
        let size = &cfg["minimum_size"];
        let min_clipped = size.get("min_clipped_height").and_then(Value::as_i64).map(|v| v as i32);
        let clipped = self.max_free_tree_height(tree_height, trunk_origin);
        if !(clipped >= tree_height || min_clipped.is_some_and(|m| clipped >= m)) {
            return false;
        }
        if let Some(rp) = rp
            && !self.place_roots(rp, origin, trunk_origin)
        {
            return false;
        }
        let attachments = self.place_trunk(clipped, trunk_origin);
        for a in attachments {
            self.create_foliage(fp, a, foliage_height, leaf_radius);
        }
        true
    }

    /// `FeatureSize.getSizeAtHeight`.
    fn size_at(&self, tree_height: i32, y: i32) -> i32 {
        let s = &self.cfg["minimum_size"];
        if ty(s) == "three_layers_feature_size" {
            if y < num(s, "limit", 1) {
                num(s, "lower_size", 0)
            } else if y >= tree_height - num(s, "upper_limit", 1) {
                num(s, "upper_size", 1)
            } else {
                num(s, "middle_size", 1)
            }
        } else if y < num(s, "limit", 1) {
            num(s, "lower_size", 0)
        } else {
            num(s, "upper_size", 1)
        }
    }

    /// `TreeFeature.getMaxFreeTreeHeight`.
    fn max_free_tree_height(&mut self, max_height: i32, at: IVec3) -> i32 {
        let ignore_vines = self.cfg["ignore_vines"].as_bool().unwrap_or(false);
        for y in 0..=max_height + 1 {
            let r = self.size_at(max_height, y);
            for x in -r..=r {
                for z in -r..=r {
                    let p = at + IVec3::new(x, y, z);
                    let here = self.level.get(p);
                    let vine = !ignore_vines && is_vine_block(&*self.level, here);
                    if !self.is_free(p) || vine {
                        return y - 2;
                    }
                }
            }
        }
        max_height
    }

    // --- trunk placers ---------------------------------------------------

    fn place_trunk(&mut self, h: i32, origin: IVec3) -> Vec<Attachment> {
        let cfg: &'a Value = self.cfg;
        let tp = &cfg["trunk_placer"];
        match ty(tp) {
            "straight_trunk_placer" => {
                self.below_trunk(origin - IVec3::Y);
                for y in 0..h {
                    self.place_log(origin + IVec3::Y * y, 0);
                }
                vec![Attachment::new(origin + IVec3::Y * h, 0, false)]
            }
            "forking_trunk_placer" => self.forking(h, origin),
            "poplar_trunk_placer" => self.poplar_trunk(tp, h, origin),
            "giant_trunk_placer" => self.giant(h, origin),
            "mega_jungle_trunk_placer" => {
                let mut out = self.giant(h, origin);
                let mut branch = h - 2 - self.rng.next_int(4);
                while branch > h / 2 {
                    let angle = self.rng.next_float() * std::f32::consts::TAU;
                    let (mut bx, mut bz) = (0, 0);
                    for b in 0..5 {
                        bx = (1.5 + angle.cos() * b as f32) as i32;
                        bz = (1.5 + angle.sin() * b as f32) as i32;
                        self.place_log(origin + IVec3::new(bx, branch - 3 + b / 2, bz), 0);
                    }
                    out.push(Attachment::new(origin + IVec3::new(bx, branch, bz), -2, false));
                    branch -= 2 + self.rng.next_int(4);
                }
                out
            }
            "dark_oak_trunk_placer" => self.dark_oak(h, origin),
            "fancy_trunk_placer" => self.fancy(h, origin),
            "bending_trunk_placer" => {
                let dir = HORIZONTAL[self.rng.next_int(4) as usize];
                let log_height = h - 1;
                let mut pos = origin;
                self.below_trunk(pos - IVec3::Y);
                let min_leaves = num(tp, "min_height_for_leaves", 1);
                let mut out = Vec::new();
                for i in 0..=log_height {
                    if i + 1 >= log_height + self.rng.next_int(2) {
                        pos += dir;
                    }
                    if self.valid_tree_pos(pos) {
                        self.place_log(pos, 0);
                    }
                    if i >= min_leaves {
                        out.push(Attachment::new(pos, 0, false));
                    }
                    pos += IVec3::Y;
                }
                let bend = int(&tp["bend_length"], self.rng);
                for _ in 0..=bend {
                    if self.valid_tree_pos(pos) {
                        self.place_log(pos, 0);
                    }
                    out.push(Attachment::new(pos, 0, false));
                    pos += dir;
                }
                out
            }
            "upwards_branching_trunk_placer" => self.upwards_branching(tp, h, origin),
            "cherry_trunk_placer" => self.cherry(tp, h, origin),
            _ => Vec::new(),
        }
    }

    /// R7c: `PoplarTrunkPlacer` (the dappled forest's poplars): a straight
    /// trunk with one to four sideways logs at the foliage's foot, in a
    /// shuffled order of the four horizontal directions (drawn each layer,
    /// `Direction.allShuffled`).
    fn poplar_trunk(&mut self, tp: &Value, h: i32, origin: IVec3) -> Vec<Attachment> {
        self.below_trunk(origin - IVec3::Y);
        let up_to = h - int(&tp["trunk_height_above_branches"], self.rng);
        for y in 0..h {
            let p = origin + IVec3::Y * y;
            self.place_log(p, 0);
            let mut all = super::DIRECTIONS;
            self.rng.shuffle(&mut all);
            let dirs: Vec<IVec3> = all.into_iter().filter(|d| d.y == 0).collect();
            if up_to - 1 == y {
                let branches = int(&tp["branch_amount"], self.rng).clamp(0, 4) as usize;
                for &d in &dirs[..branches] {
                    self.place_log(p + d, if d.x != 0 { 1 } else { 2 });
                }
            }
        }
        vec![Attachment::new(origin + IVec3::Y * up_to, 0, false)]
    }

    fn forking(&mut self, h: i32, origin: IVec3) -> Vec<Attachment> {
        self.below_trunk(origin - IVec3::Y);
        let mut out = Vec::new();
        let lean = HORIZONTAL[self.rng.next_int(4) as usize];
        let lean_height = h - self.rng.next_int(4) - 1;
        let mut lean_steps = 3 - self.rng.next_int(3);
        let (mut tx, mut tz) = (origin.x, origin.z);
        let mut ey = None;
        for yo in 0..h {
            let yy = origin.y + yo;
            if yo >= lean_height && lean_steps > 0 {
                tx += lean.x;
                tz += lean.z;
                lean_steps -= 1;
            }
            if self.place_log(IVec3::new(tx, yy, tz), 0) {
                ey = Some(yy + 1);
            }
        }
        if let Some(ey) = ey {
            out.push(Attachment::new(IVec3::new(tx, ey, tz), 1, false));
        }
        let (mut tx, mut tz) = (origin.x, origin.z);
        let branch = HORIZONTAL[self.rng.next_int(4) as usize];
        if branch != lean {
            let branch_pos = lean_height - self.rng.next_int(2) - 1;
            let mut steps = 1 + self.rng.next_int(3);
            let mut ey = None;
            let mut yo = branch_pos;
            while yo < h && steps > 0 {
                if yo >= 1 {
                    let yy = origin.y + yo;
                    tx += branch.x;
                    tz += branch.z;
                    if self.place_log(IVec3::new(tx, yy, tz), 0) {
                        ey = Some(yy + 1);
                    }
                }
                yo += 1;
                steps -= 1;
            }
            if let Some(ey) = ey {
                out.push(Attachment::new(IVec3::new(tx, ey, tz), 0, false));
            }
        }
        out
    }

    fn giant(&mut self, h: i32, origin: IVec3) -> Vec<Attachment> {
        let below = origin - IVec3::Y;
        for d in [IVec3::ZERO, IVec3::X, IVec3::Z, IVec3::X + IVec3::Z] {
            self.below_trunk(below + d);
        }
        for hh in 0..h {
            self.place_log_if_free(origin + IVec3::new(0, hh, 0));
            if hh < h - 1 {
                self.place_log_if_free(origin + IVec3::new(1, hh, 0));
                self.place_log_if_free(origin + IVec3::new(1, hh, 1));
                self.place_log_if_free(origin + IVec3::new(0, hh, 1));
            }
        }
        vec![Attachment::new(origin + IVec3::Y * h, 0, true)]
    }

    fn dark_oak(&mut self, h: i32, origin: IVec3) -> Vec<Attachment> {
        let below = origin - IVec3::Y;
        for d in [IVec3::ZERO, IVec3::X, IVec3::Z, IVec3::X + IVec3::Z] {
            self.below_trunk(below + d);
        }
        let lean = HORIZONTAL[self.rng.next_int(4) as usize];
        let lean_height = h - self.rng.next_int(4);
        let mut lean_steps = 2 - self.rng.next_int(3);
        let (x, y, z) = (origin.x, origin.y, origin.z);
        let (mut tx, mut tz) = (x, z);
        let ey = y + h - 1;
        for dy in 0..h {
            if dy >= lean_height && lean_steps > 0 {
                tx += lean.x;
                tz += lean.z;
                lean_steps -= 1;
            }
            let p = IVec3::new(tx, y + dy, tz);
            let b = self.level.get(p);
            if air(b) || b.is_leaves() {
                self.place_log(p, 0);
                self.place_log(p + IVec3::X, 0);
                self.place_log(p + IVec3::Z, 0);
                self.place_log(p + IVec3::X + IVec3::Z, 0);
            }
        }
        let mut out = vec![Attachment::new(IVec3::new(tx, ey, tz), 0, true)];
        for ox in -1..=2 {
            for oz in -1..=2 {
                if (!(0..=1).contains(&ox) || !(0..=1).contains(&oz)) && self.rng.next_int(3) <= 0 {
                    let length = self.rng.next_int(3) + 2;
                    for by in 0..length {
                        self.place_log(IVec3::new(x + ox, ey - by - 1, z + oz), 0);
                    }
                    out.push(Attachment::new(IVec3::new(x + ox, ey, z + oz), 0, false));
                }
            }
        }
        out
    }

    fn fancy(&mut self, tree_height: i32, origin: IVec3) -> Vec<Attachment> {
        let height = tree_height + 2;
        let trunk_height = (f64::from(height) * 0.618).floor() as i32;
        self.below_trunk(origin - IVec3::Y);
        let clusters_per_y = 1.min((1.382 + (f64::from(height) / 13.0).powi(2)).floor() as i32);
        let trunk_top = origin.y + trunk_height;
        let mut relative_y = height - 5;
        // (attachment position, branch base y)
        let mut coords: Vec<(IVec3, i32)> = vec![(origin + IVec3::Y * relative_y, trunk_top)];
        while relative_y >= 0 {
            let shape = tree_shape(height, relative_y);
            if shape >= 0.0 {
                for _ in 0..clusters_per_y {
                    let radius = f64::from(shape) * (f64::from(self.rng.next_float()) + 0.328);
                    let angle = f64::from(self.rng.next_float()) * 2.0 * std::f64::consts::PI;
                    let x = radius * angle.sin() + 0.5;
                    let z = radius * angle.cos() + 0.5;
                    let start = origin + IVec3::new(x.floor() as i32, relative_y - 1, z.floor() as i32);
                    let end = start + IVec3::Y * 5;
                    if self.make_limb(start, end, false) {
                        let dx = origin.x - start.x;
                        let dz = origin.z - start.z;
                        let branch_height = f64::from(start.y) - f64::from(dx * dx + dz * dz).sqrt() * 0.381;
                        let branch_top =
                            if branch_height > f64::from(trunk_top) { trunk_top } else { branch_height as i32 };
                        let base = IVec3::new(origin.x, branch_top, origin.z);
                        if self.make_limb(base, start, false) {
                            coords.push((start, base.y));
                        }
                    }
                }
            }
            relative_y -= 1;
        }
        self.make_limb(origin, origin + IVec3::Y * trunk_height, true);
        // `makeBranches`.
        for &(end, base_y) in &coords {
            let base = IVec3::new(origin.x, base_y, origin.z);
            if base != end && f64::from(base_y - origin.y) >= f64::from(height) * 0.2 {
                self.make_limb(base, end, true);
            }
        }
        coords
            .into_iter()
            .filter(|&(_, base_y)| f64::from(base_y - origin.y) >= f64::from(height) * 0.2)
            .map(|(p, _)| Attachment::new(p, 0, false))
            .collect()
    }

    /// `FancyTrunkPlacer.makeLimb`.
    fn make_limb(&mut self, start: IVec3, end: IVec3, place: bool) -> bool {
        if !place && start == end {
            return true;
        }
        let delta = end - start;
        let steps = delta.x.abs().max(delta.y.abs()).max(delta.z.abs());
        let (dx, dy, dz) =
            (delta.x as f32 / steps as f32, delta.y as f32 / steps as f32, delta.z as f32 / steps as f32);
        for i in 0..=steps {
            let p = start
                + IVec3::new(
                    (0.5 + i as f32 * dx).floor() as i32,
                    (0.5 + i as f32 * dy).floor() as i32,
                    (0.5 + i as f32 * dz).floor() as i32,
                );
            if place {
                // `getLogAxis`.
                let (xd, zd) = ((p.x - start.x).abs(), (p.z - start.z).abs());
                let max = xd.max(zd);
                let axis = if max > 0 && xd == max {
                    1
                } else if max > 0 {
                    2
                } else {
                    0
                };
                self.place_log(p, axis);
            } else if !self.is_free(p) {
                return false;
            }
        }
        true
    }

    fn upwards_branching(&mut self, tp: &Value, h: i32, origin: IVec3) -> Vec<Attachment> {
        let mut out = Vec::new();
        let chance = fnum(tp, "place_branch_per_log_probability", 0.0);
        for hp in 0..h {
            let current = origin.y + hp;
            let p = IVec3::new(origin.x, current, origin.z);
            if self.place_log(p, 0) && hp < h - 1 && self.rng.next_float() < chance {
                let dir = HORIZONTAL[self.rng.next_int(4) as usize];
                let len = int(&tp["extra_branch_length"], self.rng);
                let branch_pos = 0.max(len - int(&tp["extra_branch_length"], self.rng) - 1);
                let mut steps = int(&tp["extra_branch_steps"], self.rng);
                // `placeBranch`.
                let mut along = current + branch_pos;
                let (mut lx, mut lz) = (p.x, p.z);
                let mut i = branch_pos;
                while i < h && steps > 0 {
                    if i >= 1 {
                        let ph = current + i;
                        lx += dir.x;
                        lz += dir.z;
                        along = ph;
                        let q = IVec3::new(lx, ph, lz);
                        if self.place_log(q, 0) {
                            along = ph + 1;
                        }
                        out.push(Attachment::new(q, 0, false));
                    }
                    i += 1;
                    steps -= 1;
                }
                if along - current > 1 {
                    let f = IVec3::new(lx, along, lz);
                    out.push(Attachment::new(f, 0, false));
                    out.push(Attachment::new(f - IVec3::Y * 2, 0, false));
                }
            }
            if hp == h - 1 {
                out.push(Attachment::new(IVec3::new(origin.x, current + 1, origin.z), 0, false));
            }
        }
        out
    }

    fn cherry(&mut self, tp: &Value, h: i32, origin: IVec3) -> Vec<Attachment> {
        self.below_trunk(origin - IVec3::Y);
        let start = &tp["branch_start_offset_from_top"];
        let (lo, hi) = (num(start, "min_inclusive", -4), num(start, "max_inclusive", -3));
        let first = 0.max(h - 1 + self.rng.between(lo, hi));
        let mut second = 0.max(h - 1 + self.rng.between(lo, hi - 1));
        if second >= first {
            second += 1;
        }
        let count = int(&tp["branch_count"], self.rng);
        let middle = count == 3;
        let both = count >= 2;
        let trunk_height = if middle {
            h
        } else if both {
            first.max(second) + 1
        } else {
            first + 1
        };
        for y in 0..trunk_height {
            self.place_log(origin + IVec3::Y * y, 0);
        }
        let mut out = Vec::new();
        if middle {
            out.push(Attachment::new(origin + IVec3::Y * trunk_height, 0, false));
        }
        let dir = HORIZONTAL[self.rng.next_int(4) as usize];
        out.push(self.cherry_branch(tp, h, origin, dir, first, first < trunk_height - 1));
        if both {
            out.push(self.cherry_branch(tp, h, origin, -dir, second, second < trunk_height - 1));
        }
        out
    }

    /// `CherryTrunkPlacer.generateBranch`; side logs lie along the tree's
    /// direction's axis.
    fn cherry_branch(&mut self, tp: &Value, h: i32, origin: IVec3, dir: IVec3, offset: i32, up: bool) -> Attachment {
        let sideways = if dir.x != 0 { 1 } else { 2 };
        let mut pos = origin + IVec3::Y * offset;
        let end_offset = h - 1 + int(&tp["branch_end_offset_from_top"], self.rng);
        let away = up || end_offset < offset;
        let distance = int(&tp["branch_horizontal_length"], self.rng) + i32::from(away);
        let end = origin + dir * distance + IVec3::Y * end_offset;
        for _ in 0..if away { 2 } else { 1 } {
            pos += dir;
            self.place_log(pos, sideways);
        }
        let vertical = if end.y > pos.y { IVec3::Y } else { IVec3::NEG_Y };
        loop {
            let d = (pos - end).abs();
            let distance = d.x + d.y + d.z;
            if distance == 0 {
                return Attachment::new(end + IVec3::Y, 0, false);
            }
            let chance = (end.y - pos.y).abs() as f32 / distance as f32;
            let grow_up = self.rng.next_float() < chance;
            pos += if grow_up { vertical } else { dir };
            self.place_log(pos, if grow_up { 0 } else { sideways });
        }
    }

    // --- root placer -----------------------------------------------------

    /// `MangroveRootPlacer.placeRoots`.
    fn place_roots(&mut self, rp: &Value, origin: IVec3, trunk_origin: IVec3) -> bool {
        if ty(rp) != "mangrove_root_placer" {
            return true;
        }
        let mrp = &rp["mangrove_root_placement"];
        let mut column = origin;
        while column.y < trunk_origin.y {
            if !self.can_place_root(mrp, column) {
                return false;
            }
            column += IVec3::Y;
        }
        let mut positions = vec![trunk_origin - IVec3::Y];
        for d in HORIZONTAL {
            let p = trunk_origin + d;
            let mut in_dir = Vec::new();
            if !self.simulate_roots(mrp, p, d, trunk_origin, &mut in_dir, 0) {
                return false;
            }
            positions.extend(in_dir);
            positions.push(trunk_origin + d);
        }
        for p in positions {
            self.place_root(rp, mrp, p);
        }
        true
    }

    fn can_place_root(&mut self, mrp: &Value, p: IVec3) -> bool {
        self.valid_tree_pos(p) || {
            let b = self.level.get(p);
            in_set(&mrp["can_grow_through"], b)
        }
    }

    fn simulate_roots(
        &mut self,
        mrp: &Value,
        p: IVec3,
        dir: IVec3,
        origin: IVec3,
        out: &mut Vec<IVec3>,
        layer: i32,
    ) -> bool {
        let max_len = num(mrp, "max_root_length", 15);
        if layer == max_len || out.len() as i32 > max_len {
            return false;
        }
        for q in self.potential_roots(mrp, p, dir, origin) {
            if self.can_place_root(mrp, q) {
                out.push(q);
                if !self.simulate_roots(mrp, q, dir, origin, out, layer + 1) {
                    return false;
                }
            }
        }
        true
    }

    fn potential_roots(&mut self, mrp: &Value, p: IVec3, dir: IVec3, origin: IVec3) -> Vec<IVec3> {
        let below = p - IVec3::Y;
        let next = p + dir;
        let d = (p - origin).abs();
        let width = d.x + d.y + d.z;
        let max_width = num(mrp, "max_root_width", 8);
        let skew = fnum(mrp, "random_skew_chance", 0.2);
        if width > max_width - 3 && width <= max_width {
            if self.rng.next_float() < skew { vec![below, next - IVec3::Y] } else { vec![below] }
        } else if width > max_width || self.rng.next_float() < skew {
            vec![below]
        } else if self.rng.next_bool() {
            vec![next]
        } else {
            vec![below]
        }
    }

    fn place_root(&mut self, rp: &Value, mrp: &Value, p: IVec3) {
        let here = self.level.get(p);
        if in_set(&mrp["muddy_roots_in"], here) {
            let b = provide_state(&mrp["muddy_roots_provider"], self.level, self.rng, p);
            self.root(p, b);
            return;
        }
        if !self.can_place_root(mrp, p) {
            return;
        }
        let b = provide_state(&rp["root_provider"], self.level, self.rng, p);
        let wet = here.is_water() || here.is_waterlogged();
        let b = if b.waterloggable() { b.with_water(wet) } else { b };
        self.root(p, b);
        if let Some(above) = rp.get("above_root_placement").filter(|v| !v.is_null()) {
            let up = p + IVec3::Y;
            let chance = fnum(above, "above_root_placement_chance", 0.0);
            if self.rng.next_float() < chance && air(self.level.get(up)) {
                let b = provide_state(&above["above_root_provider"], self.level, self.rng, up);
                self.root(up, b);
            }
        }
    }

    // --- foliage placers -------------------------------------------------

    fn foliage_height(&mut self, fp: &Value, tree_height: i32) -> i32 {
        match ty(fp) {
            "spruce_foliage_placer" => 4.max(tree_height - int(&fp["trunk_height"], self.rng)),
            "pine_foliage_placer" => int(&fp["height"], self.rng),
            "mega_pine_foliage_placer" => int(&fp["crown_height"], self.rng),
            "acacia_foliage_placer" => 0,
            "dark_oak_foliage_placer" => 4,
            "random_spread_foliage_placer" => int(&fp["foliage_height"], self.rng),
            "cherry_foliage_placer" | "poplar_foliage_placer" => int(&fp["height"], self.rng),
            _ => num(fp, "height", 0),
        }
    }

    fn foliage_radius(&mut self, fp: &Value, trunk_height: i32) -> i32 {
        let r = int(&fp["radius"], self.rng);
        if ty(fp) == "pine_foliage_placer" { r + self.rng.next_int((trunk_height + 1).max(1)) } else { r }
    }

    fn create_foliage(&mut self, fp: &Value, a: Attachment, fh: i32, lr: i32) {
        let offset = int(&fp["offset"], self.rng);
        let fho = fh + a.height_offset;
        let ro = a.radius_offset;
        match ty(fp) {
            // R7c: `PoplarFoliagePlacer.createFoliage`.
            "poplar_foliage_placer" => {
                let pos = a.pos + IVec3::Y * offset;
                let r = lr + ro - 1;
                let flip = self.rng.next_bool();
                let hole = fnum(fp, "side_hole_chance", 0.0);
                self.poplar_row(pos, r - 2, fho - 1, fho, flip, hole);
                self.poplar_row(pos, r - 1, fho - 2, fho, flip, hole);
                self.poplar_row(pos, r - 1, fho - 3, fho, flip, hole);
                let mut y = fho - 4;
                while y >= 1 {
                    self.poplar_row(pos, r, y, fho, flip, hole);
                    y -= 1;
                }
                self.poplar_logs(pos, r, fho - 4, fho, flip);
                self.poplar_row(pos, r - 1, 0, fho, flip, hole);
                self.poplar_row(pos, (r - 2).clamp(1, 2), -1, fho, flip, hole);
            }
            "blob_foliage_placer" => {
                let mut yo = offset;
                while yo >= offset - fho {
                    let r = (lr + ro - 1 - yo / 2).max(0);
                    self.leaves_row(fp, a.pos, r, yo, a.double);
                    yo -= 1;
                }
            }
            "bush_foliage_placer" => {
                let mut yo = offset;
                while yo >= offset - fho {
                    self.leaves_row(fp, a.pos, lr + ro - 1 - yo, yo, a.double);
                    yo -= 1;
                }
            }
            "fancy_foliage_placer" => {
                let mut yo = offset;
                while yo >= offset - fh {
                    let r = lr + i32::from(yo != offset && yo != offset - fh);
                    self.leaves_row(fp, a.pos, r, yo, a.double);
                    yo -= 1;
                }
            }
            "spruce_foliage_placer" => {
                let mut r = self.rng.next_int(2);
                let (mut max, mut min) = (1, 0);
                let mut yo = offset;
                while yo >= -fho {
                    self.leaves_row(fp, a.pos, r, yo, a.double);
                    if r >= max {
                        r = min;
                        min = 1;
                        max = (max + 1).min(lr + ro);
                    } else {
                        r += 1;
                    }
                    yo -= 1;
                }
            }
            "pine_foliage_placer" => {
                let mut r = 0;
                let mut yo = offset;
                while yo >= offset - fho {
                    self.leaves_row(fp, a.pos, r, yo, a.double);
                    if r >= 1 && yo == offset - fho + 1 {
                        r -= 1;
                    } else if r < lr + ro {
                        r += 1;
                    }
                    yo -= 1;
                }
            }
            "mega_pine_foliage_placer" => {
                let mut prev = 0;
                for yy in a.pos.y - fho + offset..=a.pos.y + offset {
                    let yo = a.pos.y - yy;
                    let smooth = lr + ro + (yo as f32 / fho as f32 * 3.5).floor() as i32;
                    let jagged = if yo > 0 && smooth == prev && yy & 1 == 0 { smooth + 1 } else { smooth };
                    self.leaves_row(fp, IVec3::new(a.pos.x, yy, a.pos.z), jagged, 0, a.double);
                    prev = smooth;
                }
            }
            "acacia_foliage_placer" => {
                let at = a.pos + IVec3::Y * offset;
                self.leaves_row(fp, at, lr + ro, -1 - fho, a.double);
                self.leaves_row(fp, at, lr - 1, -fho, a.double);
                self.leaves_row(fp, at, lr + ro - 1, 0, a.double);
            }
            "jungle_foliage_placer" => {
                let leaf_height = if a.double { fh } else { 1 + self.rng.next_int(2) } + a.height_offset;
                let mut yo = offset;
                while yo >= offset - leaf_height {
                    self.leaves_row(fp, a.pos, lr + ro + 1 - yo, yo, a.double);
                    yo -= 1;
                }
            }
            "dark_oak_foliage_placer" => {
                let at = a.pos + IVec3::Y * offset;
                if a.double {
                    self.leaves_row(fp, at, lr + 2, -1, true);
                    self.leaves_row(fp, at, lr + 3, 0, true);
                    self.leaves_row(fp, at, lr + 2, 1, true);
                    if self.rng.next_bool() {
                        self.leaves_row(fp, at, lr, 2, true);
                    }
                } else {
                    self.leaves_row(fp, at, lr + 2, -1, false);
                    self.leaves_row(fp, at, lr + 1, 0, false);
                }
            }
            "random_spread_foliage_placer" => {
                let attempts = num(fp, "leaf_placement_attempts", 128);
                for _ in 0..attempts {
                    let d = IVec3::new(
                        self.rng.next_int(lr) - self.rng.next_int(lr),
                        self.rng.next_int(fh) - self.rng.next_int(fh),
                        self.rng.next_int(lr) - self.rng.next_int(lr),
                    );
                    self.try_leaf(a.pos + d);
                }
            }
            "cherry_foliage_placer" => {
                let at = a.pos + IVec3::Y * offset;
                let r = lr + ro - 1;
                self.leaves_row(fp, at, r - 2, fho - 3, a.double);
                self.leaves_row(fp, at, r - 1, fho - 4, a.double);
                let mut y = fho - 5;
                while y >= 0 {
                    self.leaves_row(fp, at, r, y, a.double);
                    y -= 1;
                }
                let (hang, ext) =
                    (fnum(fp, "hanging_leaves_chance", 0.0), fnum(fp, "hanging_leaves_extension_chance", 0.0));
                self.leaves_row_hanging(fp, at, r, -1, a.double, hang, ext);
                self.leaves_row_hanging(fp, at, r - 1, -2, a.double, hang, ext);
            }
            _ => {}
        }
    }

    /// `FoliagePlacer.placeLeavesRow`.
    fn leaves_row(&mut self, fp: &Value, origin: IVec3, r: i32, y: i32, double: bool) {
        let o = i32::from(double);
        for dx in -r..=r + o {
            for dz in -r..=r + o {
                if !self.skip_signed(fp, dx, y, dz, r, double) {
                    self.try_leaf(origin + IVec3::new(dx, y, dz));
                }
            }
        }
    }

    /// R7c: `PoplarFoliagePlacer.placeLeavesRow` with its
    /// `shouldSkipLocation` (a rhombus, its top two rows cut at the edge,
    /// side holes by chance).
    fn poplar_row(&mut self, origin: IVec3, r: i32, y: i32, fh: i32, flip: bool, hole: f32) {
        let partial = fh - 1 == y || fh - 2 == y;
        for dx in -r..=r {
            for dz in -r..=r {
                let corner = rhombus_cut(dx, dz, r, partial, flip);
                let (ax, az) = (dx.abs(), dz.abs());
                let skip = if partial && (ax == r || az == r) {
                    true
                } else {
                    let extra = i32::from(self.rng.next_float() <= hole);
                    !in_rhombus(r, ax, az, corner, extra)
                };
                if !skip {
                    self.try_leaf(origin + IVec3::new(dx, y, dz));
                }
            }
        }
    }

    /// R7c: `PoplarFoliagePlacer.replaceLeavesWithLog`: sideways logs out
    /// along the axes where the row is wide, in place of the leaves there.
    fn poplar_logs(&mut self, origin: IVec3, r: i32, y: i32, fh: i32, flip: bool) {
        let partial = fh - 1 == y || fh - 2 == y;
        for dx in -r..=r {
            for dz in -r..=r {
                let (ax, az) = (dx.abs(), dz.abs());
                let corner = rhombus_cut(dx, dz, r, partial, flip);
                if !(in_rhombus(r, ax, az, corner, 2) && ((az == 0 && r - ax >= 4) || (ax == 0 && r - az >= 4))) {
                    continue;
                }
                let p = origin + IVec3::new(dx, y, dz);
                // `tryPlaceLog`: where the foliage provider's state is.
                let cfg: &'a Value = self.cfg;
                let foliage = provide_state(&cfg["foliage_provider"], self.level, self.rng, p);
                if self.level.get(p) == foliage {
                    let log = provide_state(&cfg["trunk_provider"], self.level, self.rng, p);
                    let d = if az == 0 { IVec3::X } else { IVec3::Z };
                    self.leaf(p, crate::world::wood::axis_placed(log, d).unwrap_or(log));
                }
            }
        }
    }

    /// `placeLeavesRowWithHangingLeavesBelow`.
    #[allow(clippy::too_many_arguments)]
    fn leaves_row_hanging(&mut self, fp: &Value, origin: IVec3, r: i32, y: i32, double: bool, chance: f32, ext: f32) {
        self.leaves_row(fp, origin, r, y, double);
        let o = i32::from(double);
        let log = origin - IVec3::Y;
        for along in HORIZONTAL {
            // `getClockWise`: north to east, east to south, and so on.
            let to_edge = IVec3::new(-along.z, 0, along.x);
            let positive = to_edge.x > 0 || to_edge.z > 0;
            let reach = if positive { r + o } else { r };
            let mut pos = origin + IVec3::Y * (y - 1) + to_edge * reach - along * r;
            let mut k = -r;
            while k < r + o {
                let above = self.seen_leaves.contains(&(pos + IVec3::Y));
                if above && self.try_extension(chance, log, pos) {
                    self.try_extension(ext, log, pos - IVec3::Y);
                }
                k += 1;
                pos += along;
            }
        }
    }

    fn try_extension(&mut self, chance: f32, log: IVec3, pos: IVec3) -> bool {
        let d = (pos - log).abs();
        if d.x + d.y + d.z >= 7 || self.rng.next_float() > chance {
            return false;
        }
        self.try_leaf(pos)
    }

    /// `shouldSkipLocationSigned`.
    fn skip_signed(&mut self, fp: &Value, dx: i32, y: i32, dz: i32, r: i32, double: bool) -> bool {
        if ty(fp) == "dark_oak_foliage_placer" && y == 0 && double && (dx == -r || dx >= r) && (dz == -r || dz >= r) {
            return true;
        }
        let (mx, mz) =
            if double { (dx.abs().min((dx - 1).abs()), dz.abs().min((dz - 1).abs())) } else { (dx.abs(), dz.abs()) };
        self.skip(fp, mx, y, mz, r, double)
    }

    /// `shouldSkipLocation`.
    fn skip(&mut self, fp: &Value, dx: i32, y: i32, dz: i32, r: i32, double: bool) -> bool {
        match ty(fp) {
            "blob_foliage_placer" => dx == r && dz == r && (self.rng.next_int(2) == 0 || y == 0),
            "bush_foliage_placer" => dx == r && dz == r && self.rng.next_int(2) == 0,
            "fancy_foliage_placer" => {
                let (a, b) = (dx as f32 + 0.5, dz as f32 + 0.5);
                a * a + b * b > (r * r) as f32
            }
            "spruce_foliage_placer" | "pine_foliage_placer" => dx == r && dz == r && r > 0,
            "mega_pine_foliage_placer" | "jungle_foliage_placer" => dx + dz >= 7 || dx * dx + dz * dz > r * r,
            "acacia_foliage_placer" => {
                if y == 0 {
                    (dx > 1 || dz > 1) && dx != 0 && dz != 0
                } else {
                    dx == r && dz == r && r > 0
                }
            }
            "dark_oak_foliage_placer" => {
                if y == -1 && !double {
                    dx == r && dz == r
                } else {
                    y == 1 && dx + dz > r * 2 - 2
                }
            }
            "cherry_foliage_placer" => {
                let wide_hole = fnum(fp, "wide_bottom_layer_hole_chance", 0.0);
                let corner_hole = fnum(fp, "corner_hole_chance", 0.0);
                if y == -1 && (dx == r || dz == r) && self.rng.next_float() < wide_hole {
                    return true;
                }
                let corner = dx == r && dz == r;
                if r > 2 {
                    corner || (dx + dz > r * 2 - 2 && self.rng.next_float() < corner_hole)
                } else {
                    corner && self.rng.next_float() < corner_hole
                }
            }
            _ => false,
        }
    }

    // --- decorators ------------------------------------------------------

    fn decorate(&mut self, decorators: &'a Value, nested: Nested) {
        let decorators = decorators.as_array().map(Vec::as_slice).unwrap_or_default();
        for d in decorators {
            // `TreeDecorator.Context` sorts each list by height.
            let mut logs = self.out.logs.clone();
            logs.sort_by_key(|p| p.y);
            let mut leaves = self.out.leaves.clone();
            leaves.sort_by_key(|p| p.y);
            let mut roots = self.out.roots.clone();
            roots.sort_by_key(|p| p.y);
            match ty(d) {
                "beehive" => self.beehive(fnum(d, "probability", 0.0), &logs, &leaves),
                "shelf_mushroom" => self.shelf_mushrooms(fnum(d, "probability", 0.0), &logs),
                "cocoa" => {
                    if self.rng.next_float() >= fnum(d, "probability", 0.0) || logs.is_empty() {
                        continue;
                    }
                    let tree_y = logs[0].y;
                    for &p in logs.iter().filter(|p| p.y - tree_y <= 2) {
                        for dir in HORIZONTAL {
                            if self.rng.next_float() <= 0.25 {
                                let at = p - dir;
                                if air(self.level.get(at)) {
                                    let age = self.rng.next_int(3) as u8;
                                    self.decoration(at, ob::cocoa(age, facing(dir)));
                                }
                            }
                        }
                    }
                }
                "attached_to_logs" => self.attached_to_logs(d, logs),
                "trunk_vine" => {
                    for &p in &logs {
                        for d in [IVec3::NEG_X, IVec3::X, IVec3::NEG_Z, IVec3::Z] {
                            if self.rng.next_int(3) > 0 && air(self.level.get(p + d)) {
                                self.decoration(p + d, ob::vine(facing(-d)));
                            }
                        }
                    }
                }
                "leave_vine" => {
                    let p = fnum(d, "probability", 0.0);
                    for &leaf in &leaves {
                        for dir in [IVec3::NEG_X, IVec3::X, IVec3::NEG_Z, IVec3::Z] {
                            if self.rng.next_float() < p && air(self.level.get(leaf + dir)) {
                                let wall = facing(-dir);
                                let mut at = leaf + dir;
                                self.decoration(at, ob::vine(wall));
                                let mut left = 4;
                                at -= IVec3::Y;
                                while air(self.level.get(at)) && left > 0 {
                                    self.decoration(at, ob::vine(wall));
                                    at -= IVec3::Y;
                                    left -= 1;
                                }
                            }
                        }
                    }
                }
                "alter_ground" => {
                    let base = lowest(&logs, &roots);
                    let Some(min_y) = base.first().map(|p| p.y) else { continue };
                    for &p in base.iter().filter(|p| p.y == min_y) {
                        for c in
                            [IVec3::new(-1, 0, -1), IVec3::new(2, 0, -1), IVec3::new(-1, 0, 2), IVec3::new(2, 0, 2)]
                        {
                            self.ground_circle(&d["provider"], p + c);
                        }
                        for _ in 0..5 {
                            let k = self.rng.next_int(64);
                            let (xx, zz) = (k % 8, k / 8);
                            if xx == 0 || xx == 7 || zz == 0 || zz == 7 {
                                self.ground_circle(&d["provider"], p + IVec3::new(-3 + xx, 0, -3 + zz));
                            }
                        }
                    }
                }
                "attached_to_leaves" => self.attached_to_leaves(d, &leaves),
                "place_on_ground" => self.place_on_ground(d, &logs, &roots),
                "creaking_heart" => {
                    if logs.is_empty() || self.rng.next_float() >= fnum(d, "probability", 0.0) {
                        continue;
                    }
                    let mut order = logs.clone();
                    self.rng.shuffle(&mut order);
                    let site = order.into_iter().find(|&p| {
                        super::DIRECTIONS.iter().all(|&dir| {
                            let b = self.level.get(p + dir);
                            in_tag("logs", b)
                        })
                    });
                    if let Some(p) = site {
                        self.decoration(
                            p,
                            crate::world::creaking::block(0, crate::world::creaking::Activity::Dormant, true),
                        );
                    }
                }
                "pale_moss" => {
                    let mut order = logs.clone();
                    self.rng.shuffle(&mut order);
                    let Some(origin) = order.iter().copied().reduce(|a, b| if b.y < a.y { b } else { a }) else {
                        continue;
                    };
                    if self.rng.next_float() < fnum(d, "ground_probability", 0.0)
                        && let Some(patch) = super::configured_named("pale_moss_patch")
                    {
                        let mut sub = Rng(self.rng.next_u64());
                        nested(patch, self.level, &mut sub, origin + IVec3::Y);
                    }
                    let (trunk_p, leaves_p) = (fnum(d, "trunk_probability", 0.0), fnum(d, "leaves_probability", 0.0));
                    for &p in &logs {
                        if self.rng.next_float() < trunk_p && air(self.level.get(p - IVec3::Y)) {
                            self.moss_hanger(p - IVec3::Y);
                        }
                    }
                    for &p in &leaves {
                        if self.rng.next_float() < leaves_p && air(self.level.get(p - IVec3::Y)) {
                            self.moss_hanger(p - IVec3::Y);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn beehive(&mut self, probability: f32, logs: &[IVec3], leaves: &[IVec3]) {
        if logs.is_empty() || self.rng.next_float() >= probability {
            return;
        }
        let hive_y = match leaves.first() {
            Some(l) => (l.y - 1).max(logs[0].y + 1),
            None => (logs[0].y + 1 + self.rng.next_int(3)).min(logs[logs.len() - 1].y),
        };
        // `SPAWN_DIRECTIONS`: east, south and west (all but north).
        let mut sites: Vec<IVec3> = logs
            .iter()
            .filter(|p| p.y == hive_y)
            .flat_map(|&p| [IVec3::X, IVec3::Z, IVec3::NEG_X].map(|d| p + d))
            .collect();
        if sites.is_empty() {
            return;
        }
        self.rng.shuffle(&mut sites);
        let site = sites.into_iter().find(|&p| air(self.level.get(p)) && air(self.level.get(p + IVec3::Z)));
        if let Some(p) = site {
            self.decoration(p, crate::world::bees::block(true, Facing::South, 0));
        }
    }

    /// `AlterGroundDecorator.placeCircle`.
    fn ground_circle(&mut self, provider: &Value, at: IVec3) {
        for xx in -2i32..=2 {
            for zz in -2i32..=2 {
                if xx.abs() != 2 || zz.abs() != 2 {
                    let p = at + IVec3::new(xx, 0, zz);
                    for dy in (-3..=2).rev() {
                        let c = p + IVec3::Y * dy;
                        if let Some(b) = provide(provider, self.level, self.rng, c) {
                            self.decoration(c, b);
                            break;
                        }
                        if !air(self.level.get(c)) && dy < 0 {
                            break;
                        }
                    }
                }
            }
        }
    }

    /// `AttachedToLogsDecorator.place`.
    fn attached_to_logs(&mut self, d: &Value, mut logs: Vec<IVec3>) {
        self.rng.shuffle(&mut logs);
        let dirs: Vec<IVec3> =
            d["directions"].as_array().into_iter().flatten().filter_map(Value::as_str).map(super::direction).collect();
        if dirs.is_empty() {
            return;
        }
        for log in logs {
            let at = log + dirs[self.rng.next_int(dirs.len() as i32) as usize];
            if self.rng.next_float() <= fnum(d, "probability", 0.0) && air(self.level.get(at)) {
                let b = provide_state(&d["block_provider"], self.level, self.rng, at);
                self.decoration(at, b);
            }
        }
    }

    fn attached_to_leaves(&mut self, d: &Value, leaves: &[IVec3]) {
        let mut order = leaves.to_vec();
        self.rng.shuffle(&mut order);
        let dirs: Vec<IVec3> =
            d["directions"].as_array().into_iter().flatten().filter_map(Value::as_str).map(super::direction).collect();
        if dirs.is_empty() {
            return;
        }
        let p = fnum(d, "probability", 0.0);
        let (rxz, ry) = (num(d, "exclusion_radius_xz", 0), num(d, "exclusion_radius_y", 0));
        let needed = num(d, "required_empty_blocks", 1);
        let mut blacklist: FxHashSet<IVec3> = FxHashSet::default();
        for leaf in order {
            let dir = dirs[self.rng.next_int(dirs.len() as i32) as usize];
            let at = leaf + dir;
            if blacklist.contains(&at) || self.rng.next_float() >= p {
                continue;
            }
            if !(1..=needed).all(|i| air(self.level.get(leaf + dir * i))) {
                continue;
            }
            for x in -rxz..=rxz {
                for y in -ry..=ry {
                    for z in -rxz..=rxz {
                        blacklist.insert(at + IVec3::new(x, y, z));
                    }
                }
            }
            let b = provide_state(&d["block_provider"], self.level, self.rng, at);
            self.decoration(at, b);
        }
    }

    fn place_on_ground(&mut self, d: &Value, logs: &[IVec3], roots: &[IVec3]) {
        let base = lowest(logs, roots);
        let Some(&origin) = base.first() else { return };
        let (tries, radius, height) = (num(d, "tries", 128), num(d, "radius", 2), num(d, "height", 1));
        let (mut lo, mut hi) = (origin, origin);
        for p in base.iter().filter(|p| p.y == origin.y) {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        let lo = lo - IVec3::new(radius, height, radius);
        let hi = hi + IVec3::new(radius, height, radius);
        for _ in 0..tries {
            let p =
                IVec3::new(self.rng.between(lo.x, hi.x), self.rng.between(lo.y, hi.y), self.rng.between(lo.z, hi.z));
            let above = p + IVec3::Y;
            let up = self.level.get(above);
            if (air(up) || is_vine_block(&*self.level, up))
                && self.level.get(p).is_opaque()
                && self.level.ground_top(p.x, p.z) <= above.y
            {
                let b = provide_state(&d["block_state_provider"], self.level, self.rng, above);
                self.decoration(above, b);
            }
        }
    }

    /// R7c: `ShelfMushroomDecorator.place`: on a standing trunk, from its
    /// second to fifth log, one mushroom a layer at most on one of two
    /// perpendicular sides (each tried one time in four), never over
    /// another; along a fallen log, on its two sides.
    fn shelf_mushrooms(&mut self, probability: f32, logs: &[IVec3]) {
        if self.rng.next_float() >= probability || logs.is_empty() {
            return;
        }
        let shelf =
            |level: &mut dyn Level, p: IVec3| crate::world::gen5_blocks::shelf_of(level.get(p).canonical()).is_some();
        let (first, last) = (logs[0], logs[logs.len() - 1]);
        if first.y == last.y {
            let sides = if first.x != last.x { [IVec3::NEG_Z, IVec3::Z] } else { [IVec3::X, IVec3::NEG_X] };
            for &log in logs {
                for d in sides {
                    if self.rng.next_float() > 0.25 {
                        continue;
                    }
                    let p = log + d;
                    if self.shelf_room(p)
                        && !HORIZONTAL.iter().any(|&h| shelf(self.level, p + h) || shelf(self.level, log + h))
                    {
                        let age = self.rng.next_int(2) as u16;
                        self.decoration(p, crate::world::gen5_blocks::shelf_mushroom(facing(d), age));
                    }
                }
            }
            return;
        }
        let a = HORIZONTAL[self.rng.next_int(4) as usize];
        let sides = [a, IVec3::new(-a.z, 0, a.x)];
        for &log in logs {
            if !(1..=4).contains(&(log.y - first.y)) {
                continue;
            }
            for d in sides {
                if self.rng.next_float() > 0.25 {
                    continue;
                }
                let p = log + d;
                if !self.shelf_room(p) || shelf(self.level, p - IVec3::Y) {
                    continue;
                }
                let age = self.rng.next_int(2) as u16;
                self.decoration(p, crate::world::gen5_blocks::shelf_mushroom(facing(d), age));
                break;
            }
        }
    }

    /// `isBlockReplaceableWithShelfMushroom`: a replaceable cell with no
    /// water in it or on its four sides (`isWaterOrWaterNearby`).
    fn shelf_room(&mut self, p: IVec3) -> bool {
        let b = self.level.get(p);
        (air(b) || b.is_replaceable())
            && ![IVec3::ZERO, IVec3::X, IVec3::NEG_X, IVec3::NEG_Z, IVec3::Z]
                .iter()
                .any(|&d| self.level.get(p + d).is_water())
    }

    /// `PaleMossDecorator.addMossHanger`.
    fn moss_hanger(&mut self, mut p: IVec3) {
        while air(self.level.get(p - IVec3::Y)) && self.rng.next_float() >= 0.5 {
            self.decoration(p, ob::PALE_HANGING_MOSS);
            p -= IVec3::Y;
        }
        self.decoration(p, ob::PALE_HANGING_MOSS_TIP);
    }
}

/// `FoliagePlacer.isWithinRhombusShape`.
fn in_rhombus(r: i32, dx: i32, dz: i32, corner: i32, extra: i32) -> bool {
    dx + dz <= r * 2 - (corner + extra)
}

/// `FoliagePlacer.getCornerBlocksToCutForRhombusShape`.
fn rhombus_cut(dx: i32, dz: i32, r: i32, partial: bool, flip: bool) -> i32 {
    let small = if flip { (dx > 0 && dz > 0) || (dz < 0 && dx < 0) } else { (dx > 0 && dz < 0) || (dz > 0 && dx < 0) };
    if small {
        r - 1
    } else if partial {
        r + 1
    } else {
        r
    }
}

/// `TreeFeature.getLowestTrunkOrRootOfTree` (both lists sorted by height).
fn lowest(logs: &[IVec3], roots: &[IVec3]) -> Vec<IVec3> {
    if roots.is_empty() {
        logs.to_vec()
    } else if !logs.is_empty() && roots[0].y == logs[0].y {
        logs.iter().chain(roots).copied().collect()
    } else {
        roots.to_vec()
    }
}

/// `FancyTrunkPlacer.treeShape`.
fn tree_shape(height: i32, y: i32) -> f32 {
    if (y as f32) < height as f32 * 0.3 {
        return -1.0;
    }
    let radius = height as f32 / 2.0;
    let adjacent = radius - y as f32;
    let mut distance = (radius * radius - adjacent * adjacent).sqrt();
    if adjacent == 0.0 {
        distance = radius;
    } else if adjacent.abs() >= radius {
        return 0.0;
    }
    distance * 0.5
}

/// `HugeRedMushroomFeature` / `HugeBrownMushroomFeature.place` from the
/// stem's foot `origin`. Returns the blocks placed, or `None` where Java's
/// feature fails.
pub fn huge_mushroom(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, origin: IVec3) -> Option<Vec<IVec3>> {
    let red = ty(cfg) == "huge_red_mushroom";
    let radius = num(cfg, "foliage_radius", 2);
    let mut height = rng.next_int(3) + 4;
    if rng.next_int(12) == 0 {
        height *= 2;
    }
    // `isValidPosition`.
    if origin.y < crate::world::chunk::WORLD_MIN_Y + 1 || origin.y + height + 1 > crate::world::chunk::WORLD_MAX_Y {
        return None;
    }
    if !super::test(&cfg["can_place_on"], level, origin - IVec3::Y) {
        return None;
    }
    for dy in 0..=height {
        // Java passes (-1, -1): the red cap's test radius is always 0.
        let r = if red || dy <= 3 { 0 } else { radius };
        for dx in -r..=r {
            for dz in -r..=r {
                let b = level.get(origin + IVec3::new(dx, dy, dz));
                if !air(b) && !b.is_leaves() {
                    return None;
                }
            }
        }
    }
    let mut placed = Vec::new();
    let mut put = |level: &mut dyn Level, p: IVec3, b: Block| {
        let here = level.get(p);
        // `REPLACEABLE_BY_MUSHROOMS`: plants, leaves, snow and the like.
        if air(here) || here.is_leaves() || (here.is_replaceable() && !here.is_fluid()) {
            level.set(p, b);
            placed.push(p);
        }
    };
    let cap = super::provide_state(&cfg["cap_provider"], level, rng, origin);
    if red {
        for dy in height - 3..=height {
            let r = if dy < height { radius } else { radius - 1 };
            for dx in -r..=r {
                for dz in -r..=r {
                    let x_edge = dx == -r || dx == r;
                    let z_edge = dz == -r || dz == r;
                    if dy >= height || x_edge != z_edge {
                        put(level, origin + IVec3::new(dx, dy, dz), cap);
                    }
                }
            }
        }
    } else {
        for dx in -radius..=radius {
            for dz in -radius..=radius {
                let x_edge = dx == -radius || dx == radius;
                let z_edge = dz == -radius || dz == radius;
                if !x_edge || !z_edge {
                    put(level, origin + IVec3::new(dx, height, dz), cap);
                }
            }
        }
    }
    let stem = super::provide_state(&cfg["stem_provider"], level, rng, origin);
    for dy in 0..height {
        put(level, origin + IVec3::Y * dy, stem);
    }
    Some(placed)
}

/// `state.is(Blocks.VINE)`: every vine state from generation 9 (v1.2
/// Track 8); earlier generations' trees saw only the wall vines, and keep
/// their output.
fn is_vine_block(level: &dyn Level, b: Block) -> bool {
    if level.generation() >= crate::world::terrain::Generation::V9 {
        ob::is_vine(b)
    } else {
        ob::vine_wall(b).is_some()
    }
}
