//! Reused spatial buckets for local mob sensors and collision broad phase.
use super::Mob;
use glam::{DVec3, IVec3};
use rustc_hash::FxHashMap;

/// Largest mob-box extent kept in the local buckets; covers 4-block-tall ghasts.
const BOX_REACH: f64 = 4.0;

pub(super) struct MobIndex {
    heads: FxHashMap<IVec3, usize>,
    next: Vec<usize>,
    /// The cells holding a mob, as bits of `x` by [`row_of`]. Cells sixteen
    /// apart share a bit. A wide search is mostly empty cells, and this
    /// spares it a map lookup for each.
    rows: [u16; 256],
}

impl Default for MobIndex {
    fn default() -> Self {
        Self { heads: FxHashMap::default(), next: Vec::new(), rows: [0; 256] }
    }
}

fn row_of(y: i32, z: i32) -> usize {
    ((y & 15) << 4 | z & 15) as usize
}

impl MobIndex {
    pub fn rebuild(&mut self, mobs: &[Mob]) {
        self.rebuild_where(mobs, |m| {
            m.ticking() && m.alive() && (m.no_ai_tick || m.villager.as_ref().is_none_or(|v| v.active))
        });
    }
    fn rebuild_where(&mut self, mobs: &[Mob], keep: impl Fn(&Mob) -> bool) {
        self.heads.clear();
        self.rows.fill(0);
        self.next.clear();
        self.next.resize(mobs.len(), usize::MAX);
        for (i, m) in mobs.iter().enumerate() {
            if keep(m) {
                let cell = (m.pos / 8.0).floor().as_ivec3();
                self.rows[row_of(cell.y, cell.z)] |= 1 << (cell.x & 15);
                self.next[i] = self.heads.insert(cell, i).unwrap_or(usize::MAX);
            }
        }
    }
    pub fn visit(&self, pos: DVec3, radius: f64, visit: impl FnMut(usize)) {
        let radius = DVec3::splat(radius);
        self.visit_box(pos - radius, pos + radius, visit);
    }
    pub fn visit_box(&self, lo: DVec3, hi: DVec3, mut visit: impl FnMut(usize)) {
        let lo = (lo / 8.0).floor().as_ivec3();
        let hi = (hi / 8.0).floor().as_ivec3();
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                let row = self.rows[row_of(y, z)];
                if row == 0 {
                    continue;
                }
                for x in lo.x..=hi.x {
                    if row >> (x & 15) & 1 == 0 {
                        continue;
                    }
                    let mut i = self.heads.get(&IVec3::new(x, y, z)).copied().unwrap_or(usize::MAX);
                    while i != usize::MAX {
                        visit(i);
                        i = self.next[i];
                    }
                }
            }
        }
    }
    pub fn nearest(&self, mobs: &[Mob], pos: DVec3, radius: f64, predicate: impl Fn(&Mob) -> bool) -> Option<usize> {
        let mut best = radius * radius;
        let mut result = None;
        self.visit(pos, radius, |i| {
            let m = &mobs[i];
            let d = m.pos.distance_squared(pos);
            if m.alive() && predicate(m) && (d < best || d == best && result.is_some_and(|j| i < j)) {
                best = d;
                result = Some(i);
            }
        });
        result
    }
}

fn extent(m: &Mob) -> f64 {
    let (a, b) = m.aabb();
    (m.pos - a).max_element().max((b - m.pos).max_element())
}

/// Every mob, alive or not, for box queries that must also see the mobs [`MobIndex`]
/// leaves out (dead, unsimulated, inactive villagers); oversized boxes are kept separately.
#[derive(Default)]
pub(super) struct BoxIndex {
    cells: MobIndex,
    big: Vec<usize>,
    /// The largest distance from any indexed mob's position to its box's faces.
    reach: f64,
    /// Whether some mob with this uid is alive.
    alive: FxHashMap<u32, bool>,
}
impl BoxIndex {
    pub fn rebuild(&mut self, mobs: &[Mob]) {
        self.cells.rebuild_where(mobs, |m| extent(m) <= BOX_REACH);
        self.reach = 0.0;
        self.big.clear();
        self.alive.clear();
        for (i, m) in mobs.iter().enumerate() {
            let ext = extent(m);
            if ext <= BOX_REACH {
                self.reach = self.reach.max(ext);
            } else {
                self.big.push(i);
            }
            *self.alive.entry(m.uid).or_default() |= m.alive();
        }
    }
    /// Ascending indices of every mob whose box may meet `lo..hi` (a superset;
    /// callers keep their exact predicates).
    pub fn meeting(&self, lo: DVec3, hi: DVec3, out: &mut Vec<usize>) {
        // A little slack covers rounding at cell edges.
        let reach = DVec3::splat(self.reach + 1.0 / 64.0);
        out.clear();
        self.cells.visit_box(lo - reach, hi + reach, |i| out.push(i));
        out.extend_from_slice(&self.big);
        out.sort_unstable();
    }
    pub fn uid_alive(&self, uid: u32) -> bool {
        self.alive.get(&uid).copied().unwrap_or(false)
    }
    pub fn len(&self) -> usize {
        self.cells.next.len()
    }
    pub(super) fn soak_len(&self) -> usize {
        self.cells.soak_len() + self.big.len() + self.alive.len()
    }
}

/// Java's mob pushing (`LivingEntity.pushEntities` and `Entity.push`) on a
/// grid sized to the widest mob, so each mob only meets the few mobs whose
/// boxes can touch it; buffers are reused between ticks.
#[derive(Default)]
pub(super) struct Separation {
    heads: FxHashMap<(i32, i32), u32>,
    next: Vec<u32>,
    parts: Vec<Part>,
    push: Vec<DVec3>,
    /// v1.14 Track 5: the vehicle ids mobs ride, sorted.
    ridden: Vec<u32>,
    /// R10 (MOB-02a): per mob, the other mobs in its `getPushableEntities`
    /// list that aren't passengers (`pushEntities`' cramming count).
    pub(super) crowd: Vec<u16>,
}

#[derive(Clone, Copy)]
struct Part {
    pos: DVec3,
    half_width: f64,
    height: f64,
    /// Ticking and alive: runs `pushEntities` this tick.
    pushes: bool,
    /// `isPushable` (ticking, alive; not a sleeping or inactive villager) and
    /// not a vehicle with a rider; moved by pushes (not a shulker).
    pushable: bool,
    /// R10: counted toward a pusher's cramming (alive, pushable in Java's
    /// sense, not a passenger; bats aren't pushable).
    counted: bool,
}

const NONE: u32 = u32::MAX;

/// `Entity.push(Entity)`: 0.05 blocks a tick along the larger horizontal
/// axis' square root, as a velocity in blocks per second for `pusher`'s
/// side; the pushed mob gets the opposite.
pub(super) fn java_push(pusher: DVec3, pushed: DVec3) -> Option<DVec3> {
    let (mut dx, mut dz) = (pusher.x - pushed.x, pusher.z - pushed.z);
    let mut d = dx.abs().max(dz.abs());
    if d < 0.01 {
        return None;
    }
    d = d.sqrt();
    dx /= d;
    dz /= d;
    let f = (1.0 / d).min(1.0);
    Some(DVec3::new(dx * f * 0.05, 0.0, dz * f * 0.05) * 20.0)
}

impl Separation {
    /// Every ticking mob pushes each pushable mob whose box intersects its
    /// own (`getPushableEntities`), so an overlapping pair is pushed twice a
    /// tick, once by each. Pushes add to velocities for the next tick.
    pub fn run(&mut self, mobs: &mut [Mob], dt: f64) {
        self.parts.clear();
        self.heads.clear();
        self.next.clear();
        self.push.clear();
        self.crowd.clear();
        self.ridden.clear();
        self.ridden.extend(mobs.iter().filter_map(|m| m.riding));
        self.ridden.sort_unstable();
        let mut widest = 0.0f64;
        for m in mobs.iter() {
            let shape = m.shape();
            let asleep = m.villager.as_ref().is_some_and(|v| !v.active && !m.no_ai_tick || v.sleeping);
            let pushes = m.ticking() && m.alive() && m.kind != super::MobKind::Bat;
            // `Entity.push`: `!isVehicle()`. A mob's own rider would push it
            // along otherwise.
            let vehicle = m.mount.as_ref().is_some_and(|s| s.rider.is_some())
                || self.ridden.binary_search(&(super::mounts::MOB_VEHICLE | m.uid)).is_ok();
            widest = widest.max(shape.half_width);
            self.parts.push(Part {
                pos: m.pos,
                half_width: shape.half_width,
                height: shape.height,
                pushes,
                pushable: pushes
                    // v1.1 Track 2 (MOB-02a): `LivingEntity.isPushable` is
                    // false on a ladder or vine (`onClimbable`).
                    && !m.climbing
                    && !asleep
                    && !vehicle
                    && m.riding.is_none()
                    && m.creaking.as_ref().is_none_or(|s| s.can_move)
                    // R10 (MOB-02a): `Shulker.push(Entity)` does nothing and
                    // its motion stays zero, so nothing pushes a shulker;
                    // its own `pushEntities` still pushes the others away.
                    && m.kind != super::MobKind::Shulker,
                counted: m.alive() && m.riding.is_none() && m.kind != super::MobKind::Bat && !m.climbing,
            });
        }
        self.next.resize(mobs.len(), NONE);
        self.push.resize(mobs.len(), DVec3::ZERO);
        self.crowd.resize(mobs.len(), 0);
        // Two boxes touch only within the sum of their half-widths.
        let cell = (widest * 2.0).max(1.0);
        let key = |p: DVec3| ((p.x / cell).floor() as i32, (p.z / cell).floor() as i32);
        for i in 0..mobs.len() {
            let part = self.parts[i];
            if part.pushable || part.counted {
                self.next[i] = self.heads.insert(key(part.pos), i as u32).unwrap_or(NONE);
            }
        }
        let scale = dt / 0.05;
        for i in 0..mobs.len() {
            let a = self.parts[i];
            if !a.pushes {
                continue;
            }
            let (cx, cz) = key(a.pos);
            for dz in -1..=1 {
                for dx in -1..=1 {
                    let mut j = self.heads.get(&(cx + dx, cz + dz)).copied().unwrap_or(NONE);
                    while j != NONE {
                        let b = self.parts[j as usize];
                        let at = j as usize;
                        j = self.next[at];
                        if at == i {
                            continue;
                        }
                        let w = a.half_width + b.half_width;
                        let touching = (b.pos.x - a.pos.x).abs() < w
                            && (b.pos.z - a.pos.z).abs() < w
                            && a.pos.y < b.pos.y + b.height
                            && b.pos.y < a.pos.y + a.height;
                        if !touching {
                            continue;
                        }
                        if b.counted {
                            self.crowd[i] = self.crowd[i].saturating_add(1);
                        }
                        if !b.pushable {
                            continue;
                        }
                        // `a.doPush(b)` is `b.push(a)`.
                        let Some(v) = java_push(a.pos, b.pos) else { continue };
                        self.push[at] -= v * scale;
                        if a.pushable {
                            self.push[i] += v * scale;
                        }
                    }
                }
            }
        }
        for (m, push) in mobs.iter_mut().zip(&self.push) {
            m.vel += *push;
        }
    }
}

/// v1.0 Track 3: entry counts for the long-session soak (`crate::soak`).
impl MobIndex {
    pub(super) fn soak_len(&self) -> usize {
        self.heads.len() + self.next.len()
    }
}

impl Separation {
    pub(super) fn soak_len(&self) -> usize {
        self.heads.len() + self.next.len() + self.parts.len() + self.push.len() + self.crowd.len() + self.ridden.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::MobKind;

    #[test]
    fn box_index_meeting_covers_every_touching_mob() {
        let kinds = [
            MobKind::Ghast,
            MobKind::HappyGhast,
            MobKind::Villager,
            MobKind::IronGolem,
            MobKind::Zombie,
            MobKind::Slime,
            MobKind::Ravager,
            MobKind::Wither,
            MobKind::Warden,
            MobKind::Sniffer,
        ];
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut mobs: Vec<Mob> = (0..320)
            .map(|i| {
                let pos = DVec3::new(next() * 80.0 - 40.0, next() * 80.0 - 40.0, next() * 80.0 - 40.0);
                let mut m = Mob::new(kinds[i % kinds.len()], pos, 0.0);
                if i % 17 == 0 {
                    m.dying = Some(0.0);
                }
                if i % 13 == 0 {
                    m.simulation_active = false;
                }
                if i % 10 == 2
                    && let Some(v) = m.villager.as_mut()
                {
                    v.active = false;
                }
                m
            })
            .collect();
        mobs[5].set_size(127);
        mobs[15].set_size(10);
        mobs[25].set_size(6);
        mobs[1].pos.x = -40.0;
        mobs[2].pos.z = 40.0;
        let mut index = BoxIndex::default();
        index.rebuild(&mobs);
        let mut actual = Vec::new();
        let mut check = |lo: DVec3, hi: DVec3| {
            let boxes_meet = |(a, b): (DVec3, DVec3)| a.cmplt(hi).all() && lo.cmplt(b).all();
            let expected: Vec<usize> =
                mobs.iter().enumerate().filter_map(|(i, m)| boxes_meet(m.aabb()).then_some(i)).collect();
            index.meeting(lo, hi, &mut actual);
            assert!(actual.windows(2).all(|w| w[0] < w[1]), "candidate order or uniqueness: {actual:?}");
            for i in expected {
                assert!(actual.binary_search(&i).is_ok(), "missing touching mob {i} for {lo:?}..{hi:?}");
            }
        };
        for m in &mobs {
            check(m.pos - DVec3::splat(0.05), m.pos + DVec3::splat(0.05));
        }
        for q in 0..500 {
            let center = if q % 3 == 0 {
                let i = (next() * mobs.len() as f64) as usize;
                mobs[i].pos + DVec3::new(next() * 6.0 - 3.0, next() * 6.0 - 3.0, next() * 6.0 - 3.0)
            } else {
                DVec3::new(next() * 100.0 - 50.0, next() * 100.0 - 50.0, next() * 100.0 - 50.0)
            };
            let half = DVec3::new(next() * 8.0, next() * 8.0, next() * 8.0);
            let (lo, hi) = (center - half, center + half);
            check(lo, hi);
        }
    }

    #[test]
    fn box_index_huge_mob_does_not_widen_queries() {
        let mut huge = Mob::new(MobKind::Slime, DVec3::new(1000.0, 0.0, 0.0), 0.0);
        huge.set_size(127);
        // A normal mob two cells away must stay out of the query.
        let far = Mob::new(MobKind::Zombie, DVec3::new(20.0, 0.0, 0.0), 0.0);
        let mobs = vec![Mob::new(MobKind::Zombie, DVec3::ZERO, 0.0), huge, far];
        let mut index = BoxIndex::default();
        index.rebuild(&mobs);
        assert!(index.reach <= BOX_REACH);
        let mut near = Vec::new();
        index.meeting(DVec3::splat(-1.0), DVec3::splat(1.0), &mut near);
        assert_eq!(near, [0, 1]);
    }

    #[test]
    fn box_index_uid_alive() {
        let mut mobs = vec![
            Mob::new(MobKind::Zombie, DVec3::ZERO, 0.0),
            Mob::new(MobKind::Villager, DVec3::X, 0.0),
            Mob::new(MobKind::IronGolem, DVec3::Y, 0.0),
            Mob::new(MobKind::Slime, DVec3::Z, 0.0),
        ];
        mobs[0].uid = 7;
        mobs[1].uid = 7;
        mobs[2].uid = 8;
        mobs[3].uid = 9;
        mobs[0].dying = Some(0.0);
        mobs[2].dying = Some(0.0);
        let mut index = BoxIndex::default();
        index.rebuild(&mobs);
        assert!(index.uid_alive(7));
        assert!(!index.uid_alive(8));
        assert!(index.uid_alive(9));
        assert!(!index.uid_alive(10));
    }

    #[test]
    fn buckets_handle_negative_cells_and_removal() {
        let mut mobs = vec![
            Mob::new(MobKind::Zombie, DVec3::new(-8.1, 1.0, -0.1), 0.0),
            Mob::new(MobKind::Zombie, DVec3::new(-7.9, 1.0, 0.1), 0.0),
            Mob::new(MobKind::Zombie, DVec3::new(100.0, 1.0, 0.1), 0.0),
        ];
        let mut index = MobIndex::default();
        index.rebuild(&mobs);
        assert_eq!(index.nearest(&mobs, DVec3::new(-8.05, 1.0, 0.0), 1.0, |_| true), Some(0));
        mobs.swap_remove(0);
        index.rebuild(&mobs);
        assert_eq!(index.nearest(&mobs, DVec3::new(-8.05, 1.0, 0.0), 1.0, |_| true), Some(1));
        mobs[1].dying = Some(0.0);
        index.rebuild(&mobs);
        assert_eq!(index.nearest(&mobs, DVec3::new(-8.05, 1.0, 0.0), 1.0, |_| true), None);
    }

    /// The grid finds exactly the pairs an all-pairs scan pushes, including the
    /// widest mobs and mobs straddling cell borders or negative coordinates.
    #[test]
    fn separation_matches_an_all_pairs_scan() {
        let kinds = [MobKind::Zombie, MobKind::Pig, MobKind::Ghast, MobKind::Chicken, MobKind::Hoglin, MobKind::Spider];
        let mut state = 0x2545_F491_4F6C_DD1Du64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut mobs: Vec<Mob> = (0..120)
            .map(|i| {
                let pos = DVec3::new(next() * 14.0 - 7.0, 1.0 + (i % 3) as f64 * 0.8, next() * 14.0 - 7.0);
                Mob::new(kinds[i % kinds.len()], pos, 0.0)
            })
            .collect();
        mobs[7].dying = Some(0.0);
        let dt = 0.05;
        let mut expected = vec![DVec3::ZERO; mobs.len()];
        for i in 0..mobs.len() {
            for j in 0..mobs.len() {
                if i == j || !mobs[i].alive() || !mobs[j].alive() {
                    continue;
                }
                let (a, b) = (&mobs[i], &mobs[j]);
                let w = a.shape().half_width + b.shape().half_width;
                let touching = (b.pos.x - a.pos.x).abs() < w
                    && (b.pos.z - a.pos.z).abs() < w
                    && a.pos.y < b.pos.y + b.shape().height
                    && b.pos.y < a.pos.y + a.shape().height;
                if let Some(v) = java_push(a.pos, b.pos).filter(|_| touching) {
                    expected[j] -= v;
                    expected[i] += v;
                }
            }
        }
        assert!(expected.iter().any(|v| *v != DVec3::ZERO));
        Separation::default().run(&mut mobs, dt);
        for (m, want) in mobs.iter().zip(&expected) {
            assert!((m.vel - *want).length() < 1e-9, "{:?} {:?} != {:?}", m.kind, m.vel, want);
        }
    }

    /// `Entity.push` in blocks a tick: 0.05 times the dominant axis' square
    /// root, capped at 0.05 a tick on that axis once a block apart.
    #[test]
    fn pushes_follow_javas_entity_push() {
        let v = java_push(DVec3::new(0.25, 0.0, 0.0), DVec3::ZERO).unwrap() / 20.0;
        assert!((v.x - 0.05 * 0.5).abs() < 1e-12 && v.z == 0.0, "{v:?}");
        let v = java_push(DVec3::new(0.36, 0.0, 0.09), DVec3::ZERO).unwrap() / 20.0;
        assert!((v.x - 0.05 * 0.6).abs() < 1e-12 && (v.z - 0.05 * 0.15).abs() < 1e-12, "{v:?}");
        let v = java_push(DVec3::new(4.0, 0.0, 0.0), DVec3::ZERO).unwrap() / 20.0;
        assert!((v.x - 0.05).abs() < 1e-12, "{v:?}");
        assert!(java_push(DVec3::new(0.005, 0.0, -0.009), DVec3::ZERO).is_none());
    }

    /// R10 (MOB-02a): nothing pushes a shulker (`Shulker.push(Entity)`
    /// does nothing, its motion stays zero); its own `pushEntities` pushes a
    /// mob touching it once a tick.
    #[test]
    fn shulkers_push_but_are_never_pushed() {
        let mut mobs = vec![
            Mob::new(MobKind::Shulker, DVec3::new(0.5, 1.0, 0.5), 0.0),
            Mob::new(MobKind::Pig, DVec3::new(1.2, 1.0, 0.5), 0.0),
        ];
        Separation::default().run(&mut mobs, 0.05);
        assert_eq!(mobs[0].vel, DVec3::ZERO);
        let once = java_push(mobs[0].pos, mobs[1].pos).unwrap();
        assert!((mobs[1].vel + once).length() < 1e-9, "{:?}", mobs[1].vel);
        assert!(mobs[1].vel.x > 0.0, "away from the shell");
    }

    /// R10 (MOB-02a): `LivingEntity.pushEntities`' cramming: a mob meeting
    /// more than `maxEntityCramming - 1` other pushable entities that aren't
    /// passengers takes 6 `cramming` damage one tick in four; at the limit,
    /// or with the rule at 0, nobody is hurt.
    #[test]
    fn crammed_mobs_take_cramming_damage_over_the_limit() {
        use crate::entity::{Ctx, Entities, PlayerId, Target};
        use crate::physics::test_util::Grid;
        use crate::world::block::Block;
        use glam::IVec3;
        // A one-block pen keeps the pigs packed together.
        let mut w = Grid::flat(0);
        for y in 0..3 {
            for (x, z) in [(-1, -1), (-1, 0), (-1, 1), (0, -1), (0, 1), (1, -1), (1, 0), (1, 1)] {
                w.set(IVec3::new(x, y, z), Block::STONE);
            }
        }
        let c = Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            players: vec![Target::new(PlayerId(1), DVec3::new(40.5, 0.0, 0.5), true)],
            daylight: 1.0,
            spawning: false,
            raining: false,
            dimension: crate::world::terrain::Dimension::Overworld,
        };
        let hurt = |count: usize, rule: i32| {
            let mut e = Entities::new(21);
            e.max_entity_cramming = rule;
            for k in 0..count {
                e.spawn(MobKind::Pig, DVec3::new(0.5 + k as f64 * 1e-3, 0.0, 0.5));
            }
            e.ensure_mob_ids();
            for _ in 0..12 {
                e.update(0.05, &w, &c);
            }
            assert!(e.separation.crowd.iter().all(|&n| (n as usize) < count));
            e.mobs.iter().filter(|m| m.health < m.max_health() || !m.alive()).count()
        };
        assert!(hurt(25, 24) > 0, "25 pigs in one block cram each other");
        assert_eq!(hurt(24, 24), 0, "24 is the limit: 23 others don't cram");
        assert_eq!(hurt(25, 0), 0, "maxEntityCramming 0 turns it off");
        assert!(hurt(5, 4) > 0, "the rule sets the limit");
        assert_eq!(crate::simulation::damage::Cause::CRAMMING.kind, crate::simulation::damage::DamageType::Cramming);
    }
}
