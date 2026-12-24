//! GoatAi's RAM activity. The two walks share MoveToTargetSink. Only the
//! approach tracks an entity, so stepping aside after the cue can work.
use super::*;
use crate::entity::mob::brain_walk::{Walk, WalkTo};
use crate::entity::mob::head::Tracked;
use crate::entity::mob::{Ai, goals, line_of_sight};
use crate::entity::{MobSound, attributes, item::ItemEntity, path, trident::Owner};
use crate::event_cues::Cue;
use crate::knockback::{Hit, Push};
use crate::simulation::{damage::Cause, difficulty::Difficulty};
use crate::world::block::Block;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug)]
pub(super) enum Ram {
    Prepare { target: Tracked, cell: IVec3, start: IVec3, age: u8, reached: Option<u8> },
    Charge { direction: DVec3, age: u8 },
}

pub(super) fn cooldown_seconds(rng: &mut Rng, screaming: bool) -> f32 {
    let (min, max) = if screaming { (100, 300) } else { (600, 6000) };
    (min + rng.next_int(max - min + 1)) as f32 / 20.0
}

#[derive(Clone, Copy)]
enum Search {
    Nearest,
    Track(Tracked),
    Contact,
}

impl Search {
    fn accepts(self, other: Tracked) -> bool {
        let Self::Track(target) = self else { return true };
        match (target, other) {
            (Tracked::Mob(a, _), Tracked::Mob(b, _)) => a == b,
            _ => target == other,
        }
    }
}

impl Entities {
    /// NearestVisibleLivingEntities on start, the same live target through
    /// preparation (including detours out of sight), then any overlapping
    /// combat target. A charge never needs the original target to survive.
    fn ram_target<W: MobWorld + ?Sized>(&self, i: usize, w: &W, ctx: &Ctx, search: Search) -> Option<(Tracked, IVec3)> {
        let goat = &self.mobs[i];
        let range = goat.follow_range();
        let (lo, hi) = goat.aabb();
        let mut best = f64::INFINITY;
        let mut result = None;
        let mut consider = |who, pos: DVec3, eye, (min, max): (DVec3, DVec3), visible_range: f64| {
            let dist = goat.pos.distance_squared(pos);
            if !search.accepts(who)
                || dist >= best
                || matches!(search, Search::Nearest) && dist > visible_range * visible_range
                || matches!(search, Search::Contact) && !(lo.cmplt(max).all() && min.cmplt(hi).all())
                || !w.entity_ticking(pos.floor().as_ivec3())
                || !w.within_world_border(min, max)
                || !matches!(search, Search::Track(_)) && !line_of_sight(w, goat.look_eye(), eye)
            {
                return;
            }
            best = if matches!(search, Search::Contact) { 0.0 } else { dist };
            result = Some((who, pos.floor().as_ivec3()));
        };
        for t in &ctx.players {
            if t.targetable
                && t.alive
                && !t.spectator
                && !t.invulnerable
                && self.difficulty != Difficulty::Peaceful
                && !goat.allied_to_player(ctx, t)
            {
                consider(
                    Tracked::Player(t.id),
                    t.pos,
                    t.eye(),
                    t.shape.aabb(t.pos),
                    t.detection_range_for(range, goat.kind),
                );
            }
        }
        let mut visit = |j: usize| {
            let m = &self.mobs[j];
            if !m.alive()
                || !m.simulation_active
                || matches!(m.kind, MobKind::Goat | MobKind::Ghast)
                || goat.allied_to_mob(ctx, m)
            {
                return;
            }
            let eye = m.look_eye();
            consider(Tracked::Mob(m.uid, eye), m.pos, eye, m.aabb(), m.detection_range(range));
        };
        match search {
            Search::Track(Tracked::Mob(uid, _)) => {
                if let Some(j) = self.mobs.iter().position(|m| m.uid == uid) {
                    visit(j);
                }
            }
            Search::Track(_) => {}
            Search::Contact => self.mob_index.visit(goat.pos, 16.0, visit),
            Search::Nearest if range <= 64.0 => self.mob_index.visit(goat.pos, range.max(2.0), visit),
            // A command can make the cube of empty search buckets enormous.
            Search::Nearest => (0..self.mobs.len()).for_each(visit),
        }
        if self.villager_griefing {
            for d in &self.decor {
                if !d.is_hanging() && !d.settings().marker && d.health > 0.0 {
                    let eye = d.pos + DVec3::Y * d.eye_height();
                    consider(Tracked::Point(eye), d.pos, eye, d.aabb(), range);
                }
            }
        }
        result
    }

    pub(super) fn tick_goat_ram<W: MobWorld + ?Sized>(
        &mut self,
        i: usize,
        dt: f32,
        w: &W,
        ctx: &Ctx,
        events: &mut Vec<EntityEvent>,
    ) {
        let m = &mut self.mobs[i];
        let a = m.animal.as_mut().unwrap();
        let previous = a.ram;
        // CountDownCooldownTicks runs in whole ticks. Keep the existing
        // seconds field on disk without accumulating f32 subtraction error.
        if a.ram_cooldown > 0.0 {
            a.ram_cooldown = if dt == 0.05 {
                ((a.ram_cooldown * 20.0).round() - 1.0).max(0.0) / 20.0
            } else {
                (a.ram_cooldown - dt).max(0.0)
            };
            a.ramming = (a.ramming - 0.1).max(0.0);
            return;
        }
        let busy = a.long_jumping
            || a.love > 0.0
            || m.ai == Ai::Panic
            || ctx.players.iter().any(|p| {
                p.alive
                    && !p.spectator
                    && p.pos.distance_squared(m.pos) <= p.detection_range(10.0).powi(2)
                    && p.holds(|item| goals::tempted_by(MobKind::Goat, item))
            });
        if previous.is_none() && (busy || !m.on_ground && !m.in_water) {
            return;
        }
        let next = match previous {
            Some(Ram::Charge { direction, age }) => self.charge(i, w, ctx, events, direction, age),
            _ if busy => None,
            _ => self.prepare_ram(i, w, ctx, events, previous),
        };
        let m = &mut self.mobs[i];
        if next.is_none() && previous.is_some() {
            m.stop_brain_walk();
            m.head.target = None;
        }
        let a = m.animal.as_mut().unwrap();
        a.ram = next;
        let lowering = matches!(next, Some(Ram::Prepare { reached: Some(_), .. } | Ram::Charge { .. }));
        a.ramming = if lowering { (a.ramming + 0.05).min(1.0) } else { (a.ramming - 0.1).max(0.0) };
        if next.is_none() {
            a.ram_cooldown = if matches!(previous, Some(Ram::Charge { .. })) {
                cooldown_seconds(&mut self.rng, a.screaming)
            } else if a.screaming {
                5.0
            } else {
                30.0
            };
        }
    }

    fn prepare_ram<W: MobWorld + ?Sized>(
        &mut self,
        i: usize,
        w: &W,
        ctx: &Ctx,
        events: &mut Vec<EntityEvent>,
        previous: Option<Ram>,
    ) -> Option<Ram> {
        let (search, age) = match previous {
            Some(Ram::Prepare { target, age, .. }) if age < 160 => (Search::Track(target), age + 1),
            None => (Search::Nearest, 0),
            _ => return None,
        };
        let (target, cell) = self.ram_target(i, w, ctx, search)?;
        let m = &mut self.mobs[i];
        let (start, mut reached) = match previous {
            Some(Ram::Prepare { start, cell: old, reached, .. }) if old == cell => (start, reached),
            _ => {
                m.stop_goal(w);
                m.stop_stroll();
                m.stop_brain_walk();
                (m.ram_start(w, cell)?, None)
            }
        };
        m.set_look_target(target);
        if m.pos.floor().as_ivec3() == start && age - *reached.get_or_insert(age) >= 20 {
            // Aim at the far edge of the target block. WalkTarget floors it,
            // but the separate shove uses the original point and block origin.
            let edge = cell.as_dvec3() + DVec3::new(0.5, 0.0, 0.5) + (cell - start).signum().as_dvec3() * 0.5;
            let direction = (start.as_dvec3() - edge).normalize();
            m.stop_brain_walk();
            m.set_walk(Some(Walk { to: WalkTo::Point(edge), speed: 3.0, close: 0 }));
            let screaming = m.animal.as_ref().unwrap().screaming;
            let sound = m.voice_cue(if screaming { Cue::GoatScreamingPrepareRam } else { Cue::GoatPrepareRam });
            events.push(EntityEvent::Sound { sound, pos: m.pos });
            return Some(Ram::Charge { direction, age: 0 });
        }
        m.set_walk(Some(Walk { to: WalkTo::Point(start.as_dvec3()), speed: 1.25, close: 0 }));
        Some(Ram::Prepare { target, cell, start, age, reached })
    }

    fn charge<W: MobWorld + ?Sized>(
        &mut self,
        i: usize,
        w: &W,
        ctx: &Ctx,
        events: &mut Vec<EntityEvent>,
        direction: DVec3,
        age: u8,
    ) -> Option<Ram> {
        let m = &self.mobs[i];
        let body = self.ram_target(i, w, ctx, Search::Contact);
        let motion = DVec3::new(m.vel.x, 0.0, m.vel.z) / 20.0;
        let ahead = (m.pos + crate::knockback::java_normalize(motion)).floor().as_ivec3();
        if body.is_none() && ![ahead, ahead + IVec3::Y].into_iter().any(|p| w.block(p).is_some_and(horn_breaks_on)) {
            return (age < 200 && m.walking.walk.is_some()).then_some(Ram::Charge { direction, age: age + 1 });
        }

        let screaming = m.animal.as_ref().unwrap().screaming;
        let cue = if screaming { Cue::GoatScreamingRamImpact } else { Cue::GoatRamImpact };
        events.push(EntityEvent::Sound { sound: MobSound::Event(cue), pos: m.pos });
        if let Some((victim, _)) = body {
            self.ram_hit(i, ctx, events, victim, direction);
        } else if !m.is_baby() {
            let m = &mut self.mobs[i];
            let a = m.animal.as_mut().unwrap();
            if a.horns > 0 {
                a.lose_horn(&mut self.rng);
                events.push(EntityEvent::Sound { sound: MobSound::Event(Cue::GoatHornBreak), pos: m.pos });
                let horn = Item(Item::GOAT_HORN.0 + u16::from(a.horn_kind));
                let mut draw = |lo, hi| f64::from(self.rng.range(lo, hi)) * 20.0;
                let vel = DVec3::new(draw(-0.2, 0.2), draw(0.3, 0.7), draw(-0.2, 0.2));
                self.items.push(ItemEntity::new(Stack::new(horn, 1), m.pos, vel, 0.5, &mut self.rng));
            }
        }
        None
    }

    /// A regular no-aggro hurt, followed even on a refused hit by the
    /// ram's independent knockback. Each push goes through resistance.
    fn ram_hit(&mut self, i: usize, ctx: &Ctx, events: &mut Vec<EntityEvent>, victim: Tracked, direction: DVec3) {
        let m = &self.mobs[i];
        let cause = Cause::GOAT_RAM.by(Some(Owner::Mob(m.uid)));
        let damage = m.ram_damage();
        let (fast, slow) = m.effects.movement_speed_levels();
        let speed = (1.65 * m.move_ctl.ground.speed).clamp(0.2, 3.0) + 0.25 * (fast as f32 - slow as f32);
        let strength = f64::from(speed) * if m.is_baby() { 1.0 } else { 2.5 };
        let mut push = Push { strength, x: direction.x, z: direction.z };
        let pos = m.pos;
        match victim {
            Tracked::Player(id) => {
                let Some(t) = ctx.players.iter().find(|t| t.id == id) else { return };
                let flat = (pos - t.pos) * DVec3::new(1.0, 0.0, 1.0);
                let blocked = t.blocking && flat.length_squared() > 1e-9 && flat.dot(t.look) >= 0.0;
                if blocked {
                    push.strength *= 0.5;
                }
                let knockback = -flat.normalize_or_zero() * 8.0 + DVec3::Y * 8.0;
                events.push(EntityEvent::PlayerHit {
                    player: id,
                    damage,
                    knockback: knockback.as_vec3(),
                    cause,
                    java: Some(Hit::melee(pos, t.pos, 0.0, 0.0)),
                });
                events.push(EntityEvent::PlayerShove { player: id, pushes: [Some(push), None], hurt: None });
                if !blocked && !t.refuses_hit(damage, true) {
                    self.mobs[i].thorns_response(t, knockback, &mut self.rng, events);
                }
            }
            Tracked::Mob(uid, _) => {
                let Some(t) = self.mobs.iter_mut().find(|t| t.uid == uid) else { return };
                let provocation = t.provocation();
                t.hit_cause = Some(cause);
                let died = t.damage_knocked(damage, Some(Push::hurt(pos, t.pos)), &[], &mut self.rng);
                t.hit_cause = None;
                t.set_provocation(provocation);
                t.knock_back(push, &mut self.rng);
                if died {
                    events.push(EntityEvent::MobKilled {
                        kind: t.kind,
                        pos: t.pos,
                        burning: t.burning,
                        player_kill: false,
                        looting: 0,
                    });
                }
            }
            // ArmorStand.hurtServer rejects mob_attack_no_aggro. Decor has
            // no horizontal motion, but a stand still ends a ram.
            Tracked::Point(_) => {}
        }
    }
}

impl Mob {
    /// Furthest contiguous stable, zero-cost cell in each cardinal direction.
    /// Test complete paths in distance order, retaining N/E/S/W on ties.
    fn ram_start<W: MobWorld + ?Sized>(&mut self, w: &W, cell: IVec3) -> Option<IVec3> {
        let caps = self.caps(false);
        let walkable = |p| {
            w.entity_ticking(p)
                && w.block(p - IVec3::Y).is_some_and(|b| b.is_opaque() && b.is_solid())
                && caps.malus.get(path::static_type(w, p)) == 0.0
        };
        if !walkable(cell) {
            return None;
        }
        let mut choices = [cell; 4];
        let mut n = 0;
        for dir in [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X] {
            let count = (1..=7).take_while(|d| walkable(cell + dir * *d)).count();
            if count >= 4 {
                choices[n] = cell + dir * count as i32;
                n += 1;
            }
        }
        let here = self.pos.floor().as_ivec3();
        choices[..n].sort_by_key(|p| (p.as_i64vec3() - here.as_i64vec3()).length_squared());
        let mover = self.mover(self.goal_speed(1.25));
        for start in &choices[..n] {
            if let Some(path) = self.nav.create_path(w, &caps, &mover, *start, 0)
                && path.reached
            {
                // Let the sink reuse the route it just proved.
                if *start != here {
                    self.nav.move_to(w, Some(path), &mover);
                }
                return Some(*start);
            }
        }
        None
    }

    fn ram_damage(&self) -> f32 {
        let d = attributes::by_id("attack_damage").unwrap();
        let base = if self.is_baby() { 1.0 } else { f64::from(self.attack_base(2.0)) };
        self.attribute_with_base(d, base) as f32
    }
}

/// `BlockTags.SNAPS_GOAT_HORN` (26.3): `#overworld_natural_logs` (the ten
/// overworld woods' logs, any axis), stone, packed ice and iron, coal,
/// copper and emerald ore (v1.0 final Track F4 added coal ore and left
/// out stripped logs and nether stems).
fn horn_breaks_on(b: Block) -> bool {
    if let Some(v) = crate::datapack::game_tags::block(crate::datapack::game_tags::BlockTag::SnapsGoatHorn, b) {
        return v;
    }
    let base = b.base();
    matches!(
        base,
        Block::STONE
            | Block::IRON_ORE
            | Block::COAL_ORE
            | Block::COPPER_ORE
            | Block::EMERALD_ORE
            | crate::world::gadgets::PACKED_ICE
    ) || crate::world::block::Wood::ALL.iter().any(|w| w.log().base() == base)
}
