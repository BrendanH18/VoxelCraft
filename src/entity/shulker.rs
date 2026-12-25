//! v0.16 Track A: shulkers and shulker bullets (MOB-04b). Java 26.3
//! references: `Shulker` (`createAttributes`, `tick`, `canStayAt`,
//! `findAttachableSurface`, `teleportSomewhere`, `hurtServer`,
//! `hitByShulkerBullet`, `setRawPeekAmount`, `updatePeekAmount` and the
//! goals `ShulkerAttackGoal`, `ShulkerPeekGoal`, `ShulkerNearestAttackGoal`
//! and `HurtByTargetGoal`), `ShulkerBullet` (`selectNextMoveDirection`,
//! `tick`, `onHitEntity`, `onHitBlock`, `hurtServer`), and the loot table
//! `entities/shulker`. Constants are checked against
//! `tests/fixtures/java/26.3/end_cities.json`.
//!
//! A shulker never moves on its own: it sits in its block, stuck to the
//! face `attach`, opens its lid to peek or to shoot, and is armored while
//! shut. v1.2 Track 2b: its goals and targets run on the shared selector
//! ([`goals`]). Shulkers come only from End city and ship `Sentry` markers
//! ([`Entities::populate_end_cities`]), from duplication, and from commands.
use glam::{DVec3, IVec3};
use serde_json::{Value, json};

use super::{Ctx, Entities, EntityEvent, Mob, MobKind, MobSound, MobWorld, PlayerId};
use crate::entity::mob::goals::Foe;

mod goals;
use crate::color::DyeColor;
use crate::simulation::damage::{Cause, DamageType};
use crate::simulation::difficulty::Difficulty;
use crate::world::block::Block;
use crate::world::end_blocks::Dir;
pub(crate) use goals::{ATTACK_GOAL, PEEK_GOAL};

/// `Shulker.createAttributes`: max health 30.
pub const MAX_HEALTH: f32 = 30.0;
/// `xpReward`.
pub const EXPERIENCE: u32 = 5;
/// `COVERED_ARMOR_MODIFIER`: armor while the lid is shut.
pub const COVERED_ARMOR: u32 = 20;
/// `PEEK_PER_TICK`.
pub const PEEK_PER_TICK: f32 = 0.05;
/// `MAX_TELEPORT_DISTANCE`, `OTHER_SHULKER_SCAN_RADIUS`, `OTHER_SHULKER_LIMIT`.
pub const MAX_TELEPORT_DISTANCE: i32 = 8;
pub const OTHER_SHULKER_SCAN_RADIUS: f64 = 8.0;
pub const OTHER_SHULKER_LIMIT: f32 = 5.0;
/// `ShulkerBullet.SPEED` and its hit: 4 damage and 200 ticks of Levitation.
pub const BULLET_SPEED: f64 = 0.15;
pub const BULLET_DAMAGE: f32 = 4.0;
pub const LEVITATION_TICKS: u32 = 200;
/// `ShulkerBullet.getDefaultGravity` when its target is gone.
pub const BULLET_GRAVITY: f64 = 0.04;
/// `DamageSources.mobProjectile`.
pub const BULLET_CAUSE: Cause = Cause::new(DamageType::MobProjectile, "was shot by a shulker");
const TICK: f64 = 0.05;

/// The sounds a shulker makes besides its voice, played with the nearest
/// shared sounds (`SHULKER_OPEN`, `CLOSE`, `SHOOT`, `TELEPORT`,
/// `SHULKER_BULLET_HIT` and `HURT`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cue {
    Open,
    Close,
    Shoot,
    Teleport,
    BulletHit,
    BulletHurt,
}

/// A shulker's state beside the shared mob record.
#[derive(Clone, Debug)]
pub struct State {
    /// `DATA_ATTACH_FACE_ID`: the face of its cell it clings to.
    pub attach: Dir,
    /// `DATA_PEEK_ID`: how far the lid is asked to open, 0–100.
    pub peek: u8,
    /// `currentPeekAmount` and its value a tick before, 0..1.
    pub amount: f32,
    pub amount_before: f32,
    /// `DATA_COLOR_ID`: a dye colour, or none (16) for the default shell.
    pub color: Option<DyeColor>,
    /// v1.2 Track 2b: `ShulkerAttackGoal.attackTime` and
    /// `ShulkerPeekGoal.peekTime` (full updates).
    attack_time: i32,
    peek_time: i32,
    /// v1.2 Track 2b: the lid's game events this tick
    /// (`setRawPeekAmount`), and the bullet `ShulkerAttackGoal` fired: its
    /// target, where it stands and its height. The entity pass posts and
    /// spawns them.
    lid_events: Vec<crate::world::vibration::GameEvent>,
    shot: Option<(Foe, DVec3, f64)>,
    /// An accepted hit whose `hurtServer` reactions (the teleport and the
    /// duplication) [`react_to_hits`] hasn't run yet. v1.12 Track 5: they
    /// run where the hit landed, before anything else moves (they waited
    /// for the shulker's next tick before). Never saved.
    pub(crate) hurt: bool,
    pub(crate) bullet_hit: bool,
    carry: f64,
}

impl Default for State {
    fn default() -> Self {
        Self {
            attach: Dir::Down,
            peek: 0,
            amount: 0.0,
            amount_before: 0.0,
            color: None,
            attack_time: 0,
            peek_time: 0,
            lid_events: Vec::new(),
            shot: None,
            hurt: false,
            bullet_hit: false,
            carry: 0.0,
        }
    }
}

impl State {
    /// `isClosed`.
    pub fn closed(&self) -> bool {
        self.peek == 0
    }

    /// The armor the shell gives: 20 while shut.
    pub fn armor(&self) -> u32 {
        if self.closed() { COVERED_ARMOR } else { 0 }
    }

    /// `AttachFace` (Java's direction id), `Peek` and `Color` (16 for none).
    pub fn save(&self) -> Value {
        json!({"attach_face": self.attach as u8, "peek": self.peek, "color": self.color.map_or(16, |c| c as u8)})
    }

    pub fn load(v: &Value) -> Self {
        let attach = v["attach_face"].as_u64().and_then(|i| Dir::ALL.get(i as usize).copied()).unwrap_or(Dir::Down);
        let peek = v["peek"].as_u64().map_or(0, |p| p.min(100) as u8);
        let color = v["color"].as_u64().and_then(|c| DyeColor::ALL.get(c as usize).copied());
        let amount = f32::from(peek) * 0.01;
        Self { attach, peek, color, amount, amount_before: amount, ..Self::default() }
    }

    /// What a LAN client draws.
    pub fn look(&self) -> Value {
        json!({"attach_face": self.attach as u8, "color": self.color.map_or(16, |c| c as u8)})
    }

    /// The lid's place comes with every snapshot (`look::monsters`).
    pub fn apply_look(&mut self, v: &Value) {
        let loaded = Self::load(v);
        self.attach = loaded.attach;
        self.color = loaded.color;
    }

    /// `getPhysicalPeek`: how far the shell has risen, 0..1.
    pub fn physical_peek(&self) -> f32 {
        physical_peek(self.amount)
    }
}

/// `Shulker.getPhysicalPeek`.
pub fn physical_peek(amount: f32) -> f32 {
    0.5 - (std::f32::consts::PI * (0.5 + amount)).sin() * 0.5
}

/// The cell a shulker stands in (`Shulker.setPos` keeps it at the bottom
/// centre of a block).
pub fn cell(pos: DVec3) -> IVec3 {
    IVec3::new(pos.x.floor() as i32, (pos.y + 0.5).floor() as i32, pos.z.floor() as i32)
}

fn centre(cell: IVec3) -> DVec3 {
    DVec3::new(f64::from(cell.x) + 0.5, f64::from(cell.y), f64::from(cell.z) + 0.5)
}

/// `Shulker.canStayAt`: the cell is empty, the block on `face` is sturdy
/// toward it, and the fully opened shell (a block out of the face) has room.
pub fn can_stay_at<W: MobWorld + ?Sized>(w: &W, at: IVec3, face: Dir) -> bool {
    if w.block(at).is_none_or(|b| b != Block::AIR) {
        return false;
    }
    // `loadedAndEntityCanStandOnFace`: the support's face toward the cell is sturdy.
    let support = w.block(at + face.offset());
    if !support.is_some_and(|b| crate::world::mount_states::face_sturdy(b, face.opposite().offset())) {
        return false;
    }
    !w.block(at + face.opposite().offset()).is_some_and(|b| b.is_solid())
}

/// `findAttachableSurface`: the first face, in `Direction` order, it can
/// stay on.
pub fn attachable_face<W: MobWorld + ?Sized>(w: &W, at: IVec3) -> Option<Dir> {
    Dir::ALL.into_iter().find(|&d| can_stay_at(w, at, d))
}

impl Mob {
    /// A shulker's state.
    pub fn shulker(&self) -> Option<&State> {
        self.shulker.as_deref()
    }
}

/// One shulker bullet (`ShulkerBullet`): it homes on its target one axis
/// at a time, and a hit deals 4 and Levitation for 10 seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Bullet {
    pub pos: DVec3,
    /// Position at the start of the last simulation step, for rendering.
    pub previous_pos: DVec3,
    pub(super) vel: DVec3,
    /// The shooting shulker's id (never hit by its own bullet).
    pub(super) owner: u32,
    target: Option<PlayerId>,
    /// v1.2 Track 2b: a mob target (a shulker's hurt-by goal can pick
    /// one), by uid; saved as `target_mob`.
    target_mob: Option<u32>,
    pub(crate) target_uuid: super::holder::Uuid,
    pub(crate) dir: Option<Dir>,
    pub(crate) steps: i32,
    pub(crate) delta: DVec3,
    carry: f64,
    age: u32,
    /// v1.0 second gap round R8b: ticks until it can use a portal again
    /// (`Entity.portalCooldown`), saved as Java's `PortalCooldown`.
    pub portal_cooldown: u16,
    pub identity: super::objects::Identity,
    /// What a spectator watching it knows it by ([`super::targets::Watch`]).
    /// Not saved.
    pub(super) watch: u32,
    /// v1.0 second gap round R8c: its move ended inside a portal it may
    /// use. v1.2 Track 4 (GEN-04c): the portal and its entry cell, which
    /// the game takes it through later in the same tick
    /// ([`Entities::bound_bullet_departures`]); not saved.
    pub(super) portal_bound: Option<(crate::world::portal::PortalKind, IVec3)>,
}

/// `EntityTypes.SHULKER_BULLET`: 0.3125 square (v1.0 second gap round R8c).
pub(super) const BULLET_SIZE: f64 = 0.3125;

/// Seconds a bullet may fly before it is dropped (it has no lifetime in
/// Java, but a target-less bullet falls until it hits something).
const BULLET_MAX_AGE: u32 = 20 * 60;

impl Bullet {
    /// Loaded bullets outside simulation distance wait, including their
    /// unresolved Target. Unloaded bullets still expire in bullet_tick.
    fn paused<W: MobWorld + ?Sized>(&self, world: &W) -> bool {
        let pos = self.pos.floor().as_ivec3();
        !world.entity_ticking(pos) && world.loaded(pos)
    }

    pub(super) fn will_tick<W: MobWorld + ?Sized>(&self, dt: f64, world: &W) -> bool {
        self.carry + dt.max(0.) + 1e-9 >= TICK && !self.paused(world)
    }

    pub(crate) fn target_entity(&self) -> Option<super::trident::Owner> {
        super::projectile::owner_of(self.target, self.target_mob)
    }

    pub(crate) fn retarget(&mut self, target: Option<super::trident::Owner>) {
        self.target = super::saved_projectiles::player_of(target);
        self.target_mob = super::saved_projectiles::mob_of(target);
    }

    /// Its player and mob targets (tests).
    #[cfg(test)]
    pub(crate) fn targets(&self) -> (Option<PlayerId>, Option<u32>) {
        (self.target, self.target_mob)
    }

    /// A LAN client's copy: drawn only.
    pub(super) fn replica(pos: DVec3, previous_pos: DVec3) -> Self {
        Self { previous_pos, ..Self::untargeted(pos) }
    }

    pub(super) fn untargeted(pos: DVec3) -> Self {
        Self {
            pos,
            previous_pos: pos,
            vel: DVec3::ZERO,
            owner: 0,
            target: None,
            target_mob: None,
            target_uuid: Default::default(),
            dir: None,
            steps: 0,
            delta: DVec3::ZERO,
            carry: 0.0,
            age: 0,
            identity: Default::default(),
            portal_cooldown: 0,
            watch: super::targets::next_watch(),
            portal_bound: None,
        }
    }

    /// `ShulkerBullet.selectNextMoveDirection`.
    fn select_next<W: MobWorld + ?Sized>(
        &mut self,
        w: &W,
        avoid: Option<u8>,
        target: Option<(DVec3, f64)>,
        rng: &mut super::Rng,
    ) {
        // The target's feet and height (`getBbHeight() * 0.5` up).
        let (target_cell, y_offset) = match target {
            None => (self.pos.floor().as_ivec3() - IVec3::Y, 0.5),
            Some((t, height)) => (DVec3::new(t.x, t.y + height * 0.5, t.z).floor().as_ivec3(), height * 0.5),
        };
        let mut aim = DVec3::new(
            f64::from(target_cell.x) + 0.5,
            f64::from(target_cell.y) + y_offset,
            f64::from(target_cell.z) + 0.5,
        );
        let mut selection = None;
        let target_centre = target_cell.as_dvec3() + DVec3::splat(0.5);
        if target_centre.distance_squared(self.pos) >= 4.0 {
            let current = self.pos.floor().as_ivec3();
            let empty = |p: IVec3| w.block(p) == Some(Block::AIR);
            let mut options = Vec::new();
            if avoid != Some(0) {
                if current.x < target_cell.x && empty(current + IVec3::X) {
                    options.push(Dir::East);
                } else if current.x > target_cell.x && empty(current - IVec3::X) {
                    options.push(Dir::West);
                }
            }
            if avoid != Some(1) {
                if current.y < target_cell.y && empty(current + IVec3::Y) {
                    options.push(Dir::Up);
                } else if current.y > target_cell.y && empty(current - IVec3::Y) {
                    options.push(Dir::Down);
                }
            }
            if avoid != Some(2) {
                if current.z < target_cell.z && empty(current + IVec3::Z) {
                    options.push(Dir::South);
                } else if current.z > target_cell.z && empty(current - IVec3::Z) {
                    options.push(Dir::North);
                }
            }
            let mut pick = Dir::ALL[rng.next_int(6) as usize];
            if options.is_empty() {
                let mut attempts = 5;
                while !empty(current + pick.offset()) && attempts > 0 {
                    pick = Dir::ALL[rng.next_int(6) as usize];
                    attempts -= 1;
                }
            } else {
                pick = options[rng.next_int(options.len() as u32) as usize];
            }
            aim = self.pos + pick.offset().as_dvec3();
            selection = Some(pick);
        }
        self.dir = selection;
        let d = aim - self.pos;
        let len = d.length();
        self.delta = if len == 0.0 { DVec3::ZERO } else { d / len * BULLET_SPEED };
        self.steps = 10 + rng.next_int(5) as i32 * 10;
    }

    /// `new ShulkerBullet(level, owner, target, invalidStartAxis)`: from the
    /// shulker's box centre, first heading up, then turning toward the
    /// target off the shulker's own axis.
    pub(crate) fn new<W: MobWorld + ?Sized>(
        w: &W,
        from: DVec3,
        owner: u32,
        target: Foe,
        target_at: (DVec3, f64),
        avoid: u8,
        rng: &mut super::Rng,
    ) -> Self {
        let (player, mob) = match target {
            Foe::Player(id) => (Some(id), None),
            Foe::Mob(uid) => (None, Some(uid)),
        };
        let mut b = Self {
            pos: from,
            previous_pos: from,
            vel: DVec3::ZERO,
            owner,
            target: player,
            target_mob: mob,
            target_uuid: Default::default(),
            dir: Some(Dir::Up),
            steps: 0,
            delta: DVec3::ZERO,
            carry: 0.0,
            age: 0,
            identity: Default::default(),
            portal_cooldown: 0,
            watch: super::targets::next_watch(),
            portal_bound: None,
        };
        b.select_next(w, Some(avoid), Some(target_at), rng);
        b
    }
}

impl Bullet {
    /// v1.0 second gap round R12: `ShulkerBullet.addAdditionalSaveData` with
    /// `Projectile`'s owner and `Entity`'s position and motion: `Target`,
    /// `Dir` (Java's legacy id, `Direction.get3DDataValue`), `Steps` and the
    /// target delta (`TXD`, `TYD`, `TZD`). The game's age (its stand-in for a
    /// lifetime) goes with it.
    pub(super) fn save(&self) -> Value {
        use super::saved_projectiles::v3;
        let mut v = json!({
            "pos": v3(self.pos),
            "motion": v3(self.vel),
            "owner": self.owner,
            "target": self.target.map(|t| t.0),
            "target_mob": self.target_mob,
            "dir": self.dir.and_then(|d| Dir::ALL.iter().position(|&a| a == d)),
            "steps": self.steps,
            "delta": v3(self.delta),
            "age": self.age,
            "identity": self.identity.save(),
            "portal_cooldown": self.portal_cooldown,
        });
        self.target_uuid.write_reference(&mut v, "target_uuid");
        v
    }

    /// Reads [`Bullet::save`]; `None` for a malformed entry.
    pub(super) fn load(v: &Value) -> Option<Self> {
        use super::saved_projectiles::read_v3;
        let pos = read_v3(&v["pos"])?;
        Some(Self {
            pos,
            previous_pos: pos,
            vel: read_v3(&v["motion"]).unwrap_or(DVec3::ZERO),
            owner: v["owner"].as_u64().and_then(|u| u32::try_from(u).ok()).unwrap_or(0),
            target: v["target"].as_u64().and_then(|t| u32::try_from(t).ok()).map(PlayerId),
            target_mob: v["target_mob"].as_u64().and_then(|t| u32::try_from(t).ok()),
            target_uuid: super::holder::Uuid::read_reference(v, "target_uuid"),
            dir: v["dir"].as_u64().and_then(|d| Dir::ALL.get(d as usize).copied()),
            steps: v["steps"].as_i64().and_then(|s| i32::try_from(s).ok()).unwrap_or(0),
            delta: read_v3(&v["delta"]).unwrap_or(DVec3::ZERO),
            carry: 0.0,
            age: v["age"].as_u64().and_then(|a| u32::try_from(a).ok()).unwrap_or(0),
            identity: super::objects::Identity::load(&v["identity"]),
            portal_cooldown: super::portal_travel::saved_cooldown(&v["portal_cooldown"]),
            watch: super::targets::next_watch(),
            portal_bound: None,
        })
    }
}

impl Entities {
    /// v1.0 second gap round R12: the bullets in flight, under
    /// `shulker_bullets`, written only when there are any (so older saves
    /// resave unchanged). Java saves them with their chunk.
    pub(super) fn save_shulker_bullets(&self, props: &mut std::collections::BTreeMap<String, String>) {
        if !self.shulker_bullets.is_empty() {
            let list: Vec<Value> = self.shulker_bullets.iter().map(Bullet::save).collect();
            props.insert("shulker_bullets".to_string(), Value::Array(list).to_string());
        }
    }

    pub(super) fn load_shulker_bullets(&mut self, props: &std::collections::BTreeMap<String, String>) {
        if let Some(Ok(Value::Array(list))) = props.get("shulker_bullets").map(|t| serde_json::from_str::<Value>(t)) {
            self.shulker_bullets.extend(list.iter().filter_map(Bullet::load));
        }
    }
}

impl State {
    /// v1.10 Track 3: the axis of the face it is attached to (0 x, 1 y,
    /// 2 z), for `ShulkerDefenseAttackGoal.getTargetSearchArea`.
    pub(crate) fn attach_axis(&self) -> usize {
        usize::from(axis_of(self.attach))
    }
}

fn axis_of(d: Dir) -> u8 {
    match d {
        Dir::West | Dir::East => 0,
        Dir::Down | Dir::Up => 1,
        _ => 2,
    }
}

/// What a bullet ran into this tick.
enum BulletHit {
    Player(PlayerId),
    Mob(usize),
    Block,
    /// v1.0 gap Track 4c: an End crystal or a dragon part.
    Boss(super::dragon::Hit),
}

impl Entities {
    /// Per tick: every loaded shulker's `tick` and goals, then the bullets.
    pub(super) fn shulker_upkeep<W: MobWorld + ?Sized>(
        &mut self,
        dt: f64,
        world: &W,
        ctx: &Ctx,
        events: &mut Vec<EntityEvent>,
    ) {
        if self.shulker_bullets.is_empty() && !self.mobs.iter().any(|m| m.shulker.is_some()) {
            return;
        }
        self.ensure_mob_ids();
        // v1.2 Track 2b: their target selectors sense the mobs around them.
        self.mob_index.rebuild(&self.mobs);
        let mut i = 0;
        while i < self.mobs.len() {
            if self.mobs[i].shulker.is_some() && self.mobs[i].alive() && self.mobs[i].simulation_active {
                let start = events.len();
                let s = self.mobs[i].shulker.as_mut().unwrap();
                s.carry += dt.max(0.0);
                let ticks = ((s.carry + 1e-9) / TICK).floor();
                s.carry -= ticks * TICK;
                for _ in 0..ticks as u32 {
                    self.shulker_tick(i, world, ctx, events);
                }
                self.mobs[i].filter_sounds(events, start);
            }
            i += 1;
        }
        self.bullet_upkeep(dt, world, ctx, events);
    }

    /// One game tick of shulker `i`: its selectors (`serverAiStep`), then
    /// `Shulker.tick`'s new face or teleport and `updatePeekAmount`.
    fn shulker_tick<W: MobWorld + ?Sized>(&mut self, i: usize, world: &W, ctx: &Ctx, events: &mut Vec<EntityEvent>) {
        let at = cell(self.mobs[i].pos);
        {
            let m = &mut self.mobs[i];
            m.pos = centre(at);
            m.previous_pos = m.pos;
            m.vel = DVec3::ZERO;
            m.on_ground = true;
        }
        // v1.2 Track 2b: `Mob.serverAiStep`: the target selector, then the
        // goal selector (`mob::hostile`'s shulker tables).
        // v1.14 Track 11: `--still-mobs` leaves its lid as it is.
        if self.still.is_none() {
            self.hostile_targets(i, world, ctx);
            self.hostile_target_view(i);
            let (mobs, rng) = (&mut self.mobs, &mut self.rng);
            mobs[i].hostile_think(world, ctx, rng, events);
        }
        let lid = std::mem::take(&mut self.mobs[i].shulker.as_mut().unwrap().lid_events);
        for event in lid {
            self.post_mob_event(i, event);
        }
        // `ShulkerAttackGoal.tick`'s bullet and `SHULKER_SHOOT`.
        if let Some((foe, target_pos, height)) = self.mobs[i].take_shulker_shot() {
            let from = self.shulker_box_centre(i);
            let owner = self.mobs[i].uid;
            let attach = self.mobs[i].shulker.as_ref().unwrap().attach;
            let bullet = Bullet::new(world, from, owner, foe, (target_pos, height), axis_of(attach), &mut self.rng);
            self.shulker_bullets.push(bullet);
            self.sculk.shot(from, crate::world::vibration::EventSource::mob(owner));
            events.push(EntityEvent::Sound { sound: MobSound::Shulker(Cue::Shoot), pos: from });
        }
        // `tick`: a shulker that can't stay finds a new face or teleports.
        let attach = self.mobs[i].shulker.as_ref().unwrap().attach;
        let at = cell(self.mobs[i].pos);
        if self.mobs[i].riding.is_none() && !can_stay_at(world, at, attach) {
            match attachable_face(world, at) {
                Some(face) => self.mobs[i].shulker.as_mut().unwrap().attach = face,
                None => {
                    self.shulker_teleport(i, world, events);
                }
            }
        }
        // `updatePeekAmount`.
        let s = self.mobs[i].shulker.as_mut().unwrap();
        s.amount_before = s.amount;
        let want = f32::from(s.peek) * 0.01;
        if s.amount > want {
            s.amount = (s.amount - PEEK_PER_TICK).clamp(want, 1.0);
        } else if s.amount < want {
            s.amount = (s.amount + PEEK_PER_TICK).clamp(0.0, want);
        }
    }

    /// The centre of shulker `i`'s box (where bullets start).
    fn shulker_box_centre(&self, i: usize) -> DVec3 {
        let m = &self.mobs[i];
        let s = m.shulker.as_ref().unwrap();
        let out = s.attach.opposite().offset().as_dvec3();
        m.pos + DVec3::Y * 0.5 + out * f64::from(s.physical_peek()) * 0.5
    }

    /// `teleportSomewhere` for shulker `i` (see [`teleport`]).
    fn shulker_teleport<W: MobWorld + ?Sized>(&mut self, i: usize, world: &W, events: &mut Vec<EntityEvent>) -> bool {
        teleport(&mut self.mobs, i, world, &mut self.rng, &mut self.sculk, events)
    }

    /// v1.12 Track 5: `Shulker.hurtServer`'s reactions to every hit that
    /// landed since the last call ([`react_to_hits`]), with any shulker a
    /// bullet's hit leaves behind added to the world at once.
    pub(super) fn react_to_shulker_hits<W: MobWorld + ?Sized>(&mut self, world: &W, events: &mut Vec<EntityEvent>) {
        if !self.mobs.iter().any(|m| m.shulker.as_ref().is_some_and(|s| s.hurt)) {
            return;
        }
        let mut born = Vec::new();
        react_to_hits(&mut self.mobs, world, &mut self.rng, &mut self.sculk, events, &mut born);
        self.mobs.extend(born);
    }

    /// `ShulkerBullet.hurtServer` after a hit is accepted. Commands
    /// remove the bullet after processing the whole selection.
    pub(super) fn hurt_bullet(&mut self, i: usize) {
        let b = &self.shulker_bullets[i];
        if !b.identity.silent() {
            self.pending_sounds.push(EntityEvent::Sound { sound: MobSound::Shulker(Cue::BulletHurt), pos: b.pos });
        }
        let crits = crate::particles::Burst::sent(crate::particles::Kind::Crit, b.pos, 15, DVec3::splat(0.2), 0.0);
        self.particles.push(crate::particles::Request::Burst(crits));
        let source = super::sculk_events::Sculk::projectile_source(None, Some(b.owner));
        self.sculk.post(b.pos, crate::world::vibration::GameEvent::EntityDamage, source, None);
    }

    /// Bullets fly whole Java ticks.
    fn bullet_upkeep<W: MobWorld + ?Sized>(&mut self, dt: f64, world: &W, ctx: &Ctx, events: &mut Vec<EntityEvent>) {
        let mut i = 0;
        while i < self.shulker_bullets.len() {
            let b = &mut self.shulker_bullets[i];
            b.previous_pos = b.pos;
            if b.paused(world) {
                i += 1;
                continue;
            }
            b.carry += dt.max(0.0);
            let ticks = ((b.carry + 1e-9) / TICK).floor();
            b.carry -= ticks * TICK;
            let mut alive = true;
            let from = events.len();
            for _ in 0..ticks as u32 {
                if !self.bullet_tick(i, world, ctx, events) {
                    alive = false;
                    break;
                }
            }
            if alive {
                i += 1;
            } else {
                let b = self.shulker_bullets.swap_remove(i);
                let source = super::sculk_events::Sculk::projectile_source(None, (b.owner != 0).then_some(b.owner));
                self.sculk.flies("shulker_bullet", Default::default());
                // v1.1 Track 6 (AUT-01b): an entity hit posts at its hit location.
                if self.sculk.land_on_entities(events, from, source) == 0 {
                    self.sculk.land(world, b.pos, b.pos - b.previous_pos, source);
                }
                // v1.0 Track 9: `ShulkerBullet.destroy` posts `entity_damage`
                // where it is, from the bullet (named here by its owner).
                self.sculk.post(b.pos, crate::world::vibration::GameEvent::EntityDamage, source, None);
            }
        }
    }

    /// One `ShulkerBullet.tick`; `false` once it hit something.
    fn bullet_tick<W: MobWorld + ?Sized>(
        &mut self,
        i: usize,
        world: &W,
        ctx: &Ctx,
        events: &mut Vec<EntityEvent>,
    ) -> bool {
        if self.difficulty == Difficulty::Peaceful {
            return false;
        }
        // v1.2 Track 4: a bullet left bound by a tick no portal pass
        // followed (a test, a LAN replica) flies on.
        self.shulker_bullets[i].portal_bound = None;
        let mut b = self.shulker_bullets[i].clone();
        // A dying target or spectator cannot steer the bullet. Keep the
        // local number while present, even on a new shot with no UUID yet.
        // UUID-backed players can also be in another loaded level.
        let target = match (b.target, b.target_mob) {
            (Some(id), _) => {
                let player = ctx.players.iter().find(|t| t.id == id);
                if player.is_none() && !b.target_uuid.is_some() {
                    b.target = None;
                }
                player.filter(|t| t.alive && !t.spectator).map(|t| (t.pos, t.shape.height))
            }
            (None, Some(uid)) => {
                let mob = self.mobs.iter().find(|m| m.uid == uid);
                if mob.is_none() {
                    b.target_mob = None;
                }
                mob.filter(|m| m.alive()).map(|m| (m.pos, m.shape().height))
            }
            (None, None) => None,
        };
        b.age += 1;
        if b.age > BULLET_MAX_AGE
            || !world.loaded(b.pos.floor().as_ivec3())
            || crate::physics::below_world(world, b.pos)
        {
            return false;
        }
        match target {
            None => {
                if !b.identity.no_gravity() {
                    b.vel.y -= BULLET_GRAVITY;
                }
            }
            Some(_) => {
                b.delta = b.delta.map(|v| (v * 1.025).clamp(-1.0, 1.0));
                b.vel += (b.delta - b.vel) * 0.2;
            }
        }
        // `ProjectileUtil.getHitResultOnMoveVector`: blocks and entities on
        // the way, in small steps.
        let steps = ((b.vel.length() / 0.1).ceil() as u32).max(1);
        let mut hit = None;
        let mut land = None;
        for k in 1..=steps {
            let p = b.pos + b.vel * (f64::from(k) / f64::from(steps));
            if world.block(p.floor().as_ivec3()).is_some_and(|bl| bl.stops_flight()) {
                hit = Some(BulletHit::Block);
                break;
            }
            // v1.1 Track 6 (AUT-01b): an entity hit's `projectile_land` is
            // at the hit location, where the move met the box it tests.
            let at = |(lo, hi): (DVec3, DVec3)| super::projectile::hit_location(b.pos, b.pos + b.vel, lo, hi);
            if let Some(t) = ctx.players.iter().find(|t| t.alive && !t.spectator && t.contains(p)) {
                land = Some(at(t.aabb()));
                hit = Some(BulletHit::Player(t.id));
                break;
            }
            if let Some(j) = self.mobs.iter().position(|m| {
                m.alive() && (b.owner == 0 || m.uid != b.owner) && {
                    let (lo, hi) = m.aabb();
                    p.cmpge(lo - DVec3::splat(0.15)).all() && p.cmple(hi + DVec3::splat(0.15)).all()
                }
            }) {
                let (lo, hi) = self.mobs[j].aabb();
                land = Some(at((lo - DVec3::splat(0.15), hi + DVec3::splat(0.15))));
                hit = Some(BulletHit::Mob(j));
                break;
            }
            if let Some(h) = super::dragon::hit_at(self.fight.as_ref(), &self.wild_dragons, &self.crystals, p) {
                let ray =
                    super::dragon::raycast(self.fight.as_ref(), &self.wild_dragons, &self.crystals, b.pos, b.vel, 1.0);
                land = Some(ray.filter(|&(r, _)| r == h).map_or(p, |(_, t)| b.pos + b.vel * t));
                hit = Some(BulletHit::Boss(h));
                break;
            }
        }
        // R8c, v1.2 Track 4 (GEN-04c): `ShulkerBullet.tick` moves, then
        // `applyEffectsFromBlocks` marks the portal it is inside
        // (`setAsInsidePortal`: on its cooldown that restarts the cooldown;
        // a gateway cooling down lets it by) and `handlePortal` takes it
        // through at once (`isInsidePortalThisTick`): one that goes is gone
        // before its hit (`hitTargetOrDeflectSelf` only while alive), in
        // this tick. A refused Nether trip leaves it here on its cooldown,
        // and it hits.
        let moved = b.pos + b.vel;
        let r = BULLET_SIZE / 2.0;
        let (lo, hi) = (moved - DVec3::new(r, 0.0, r), moved + DVec3::new(r, BULLET_SIZE, r));
        if let Some((kind, cell)) = super::portal_travel::touched_portal(world, lo, hi)
            && (kind != crate::world::portal::PortalKind::Gateway || self.gateway_lets_in(cell))
        {
            if b.portal_cooldown > 0
                || (kind == crate::world::portal::PortalKind::Gateway && !self.gateways().leads(world, cell))
            {
                b.portal_cooldown = super::portal_travel::ENTITY_PORTAL_COOLDOWN;
            } else if kind == crate::world::portal::PortalKind::Nether && !self.nether_trips {
                b.portal_cooldown = super::portal_travel::ENTITY_PORTAL_COOLDOWN;
                self.refused_trips.push(super::portal_travel::Refused { entry: cell, pos: moved });
            } else {
                b.pos = moved;
                b.portal_cooldown = super::portal_travel::ENTITY_PORTAL_COOLDOWN;
                b.portal_bound = Some((kind, cell));
                self.shulker_bullets[i] = b;
                return true;
            }
        }
        if hit.is_none() {
            // v1.0 R15b (ENV-01a): `ShulkerBullet.tick`'s
            // `applyEffectsFromBlocks` after the move: `Projectile`'s
            // bubble column pushes.
            let from = b.pos;
            b.pos = moved;
            if let Some(dy) = super::projectile::bubble_columns(world, from, b.pos, 0.15625, 0.3125, b.vel.y, false) {
                b.vel.y = dy;
            }
            // v1.2 Track 4 (PLY-02c): and honey's side.
            if let Some(slide) = super::projectile::honey(world, b.pos, 0.15625, 0.3125, b.vel) {
                b.vel = slide;
            }
        }
        self.particles.push(crate::particles::Request::Burst(crate::particles::Burst::new(
            crate::particles::Kind::EndRod,
            b.pos - b.vel + DVec3::Y * 0.15,
            1,
        )));
        if let Some(hit) = hit {
            if let Some(at) = land {
                let landed = super::projectile::landed(at);
                events.push(match hit {
                    BulletHit::Mob(j) => landed.on_mob(&self.mobs[j]),
                    BulletHit::Player(id) => landed.on_player(id),
                    BulletHit::Boss(struck) => landed.on_boss(struck),
                    BulletHit::Block => landed,
                });
            }
            self.bullet_hit(&b, hit, world, events);
            return false;
        }
        if let Some(t) = target {
            if b.steps > 0 {
                b.steps -= 1;
                if b.steps == 0 {
                    let avoid = b.dir.map(axis_of);
                    b.select_next(world, avoid, Some(t), &mut self.rng);
                }
            }
            if let Some(d) = b.dir {
                let current = b.pos.floor().as_ivec3();
                let axis = axis_of(d);
                let goal = t.0.floor().as_ivec3();
                let blocked = world.block(current + d.offset()).is_some_and(|bl| bl.is_solid());
                let aligned = match axis {
                    0 => current.x == goal.x,
                    1 => current.y == goal.y,
                    _ => current.z == goal.z,
                };
                if blocked || aligned {
                    b.select_next(world, Some(axis), Some(t), &mut self.rng);
                }
            }
        }
        self.shulker_bullets[i] = b;
        true
    }

    /// `onHitEntity` and `onHitBlock`.
    fn bullet_hit<W: MobWorld + ?Sized>(
        &mut self,
        b: &Bullet,
        hit: BulletHit,
        world: &W,
        events: &mut Vec<EntityEvent>,
    ) {
        match hit {
            BulletHit::Player(player) => {
                let push = DVec3::new(b.vel.x, 0.0, b.vel.z).normalize_or_zero() * 2.0 + DVec3::Y * 2.0;
                events.push(EntityEvent::ArrowEffectsStart { player });
                events.push(EntityEvent::PlayerHit {
                    // v1.0 second gap round R12: `mobProjectile` takes
                    // `hurtServer`'s default push along the bullet's motion.
                    java: Some(crate::knockback::Hit::arrow(b.vel, 0)),
                    player,
                    damage: BULLET_DAMAGE,
                    knockback: push.as_vec3(),
                    cause: BULLET_CAUSE,
                });
                // v1.0 gap Track 2g: the shulker is the player's `lastHurtByMob`.
                if b.owner != 0 {
                    events.push(EntityEvent::OwnerHurt { player, attacker: b.owner });
                }
                events.push(EntityEvent::PlayerEffect {
                    player,
                    effect: crate::simulation::effects::Effect::Levitation,
                    amplifier: 0,
                    ticks: LEVITATION_TICKS,
                });
                events.push(EntityEvent::ArrowEffectsEnd);
            }
            BulletHit::Mob(j) => {
                let m = &mut self.mobs[j];
                m.hit_cause = Some(BULLET_CAUSE);
                let before = m.health;
                m.expect_hit("mob_projectile", (b.owner != 0).then_some(super::trident::Owner::Mob(b.owner)));
                // v1.0 second gap round R12: the default push along the
                // bullet's motion (it had none).
                m.damage_pushed(BULLET_DAMAGE, &[crate::knockback::Push::projectile(b.vel)], &mut self.rng);
                if m.health < before {
                    m.effects.add(crate::simulation::effects::Effect::Levitation, 0, LEVITATION_TICKS);
                    if let Some(s) = &mut m.shulker {
                        s.bullet_hit = true;
                    }
                }
                // v1.12 Track 5: `Shulker.hurtServer`'s teleport and
                // duplication inside the bullet's hit.
                self.react_to_shulker_hits(world, events);
            }
            // `mobProjectile(this, shulker)` for 4: it breaks a crystal, and
            // lands on a dragon without hurting it (a shulker isn't a
            // player); a part isn't living, so nothing levitates.
            BulletHit::Boss(struck) => {
                if !struck.is_dragon() {
                    // v1.0 gap Track 8b: the crystal's blast names the shulker.
                    let shulker =
                        self.mobs.iter().find(|m| b.owner != 0 && m.uid == b.owner && m.alive()).map(|m| m.kind);
                    let blow = super::dragon::Blow::projectile(BULLET_DAMAGE, false).blamed_on(shulker);
                    events.push(EntityEvent::DragonStruck { hit: struck, blow, by: None });
                }
            }
            BulletHit::Block => {
                let (kind, spread) = (crate::particles::Kind::Explosion, DVec3::splat(0.2));
                let blast = crate::particles::Burst::sent(kind, b.pos, 2, spread, 0.0);
                self.particles.push(crate::particles::Request::Burst(blast));
                if !b.identity.silent() {
                    events.push(EntityEvent::Sound { sound: MobSound::Shulker(Cue::BulletHit), pos: b.pos });
                }
            }
        }
    }

    /// v0.16 Track A: spawns each End city shulker (`Sentry` marker) and
    /// hangs the ship's elytra frame once. v1.1 Track 6 (GEN-05h): with the
    /// chunk that holds them, as Java's `EndCityPiece.handleDataMarker` adds
    /// them while the chunk generates: the world registers them as their
    /// chunk is installed ([`MobWorld::end_city_entities`]) and they come in
    /// the next entity pass, wherever the chunk is. (Until v1.1 they came
    /// within a second of the chunk loading; v0.16 waited for a player
    /// within 96 blocks.) The saved `structures_populated` keeps each to
    /// once, in old saves too.
    pub(super) fn populate_end_cities<W: MobWorld + ?Sized>(&mut self, w: &W) {
        // `EndSpikeFeature.placeSpike`: the crystals of a `the_end` Overworld.
        for &at in w.spike_crystals() {
            let cell = at.floor().as_ivec3();
            if w.loaded(cell) && self.structures_populated.insert(cell) {
                self.crystals.spawn(at, None, true, false);
            }
        }
        let mut due = Vec::new();
        w.end_city_entities(&mut |p, frame| {
            if !self.structures_populated.contains(&p) {
                due.push((p, frame));
            }
        });
        // In a fixed order, whatever the map's.
        due.sort_unstable_by_key(|&(p, _)| (p.x, p.y, p.z));
        for (p, frame) in due {
            if !self.structures_populated.insert(p) {
                continue;
            }
            match frame {
                // `EntityTypes.SHULKER.create(level, STRUCTURE)`: its tick
                // finds a face to cling to.
                None => {
                    let mut m = Mob::new(MobKind::Shulker, centre(p), 0.0);
                    m.persistent = true;
                    self.mobs.push(m);
                }
                // The ship's `Elytra` marker: an item frame holding an
                // elytra (v0.16 Track B's item).
                Some(facing) => {
                    let elytra = crate::inventory::Stack::new(crate::content::elytra::ELYTRA, 1);
                    self.decor.push(super::decor::Decor::structure_frame(p, facing, elytra));
                }
            }
        }
    }
}

/// v1.12 Track 5: `Shulker.hurtServer` once `LivingEntity.hurtServer` has
/// accepted a hit: under half health, one time in four
/// (`random.nextInt(4)`), it teleports; otherwise a shulker bullet's hit
/// (`#is_projectile` with a `shulker_bullet` as the direct entity) runs
/// `hitByShulkerBullet`. Java does both inside the hit, so the projectile
/// passes and hit resolution call this as soon as a hit lands, rather than
/// leaving it to the shulker's next tick. A shulker a bullet's hit leaves
/// behind goes in `born` (and counts toward the next one's crowding check)
/// until the caller adds it.
pub(super) fn react_to_hits<W: MobWorld + ?Sized>(
    mobs: &mut [Mob],
    world: &W,
    rng: &mut super::Rng,
    sculk: &mut super::sculk_events::Sculk,
    events: &mut Vec<EntityEvent>,
    born: &mut Vec<Mob>,
) {
    for i in 0..mobs.len() {
        let Some(s) = mobs[i].shulker.as_mut().filter(|s| s.hurt) else { continue };
        s.hurt = false;
        let bullet = std::mem::take(&mut s.bullet_hit);
        if mobs[i].health < MAX_HEALTH * 0.5 && rng.next_int(4) == 0 {
            teleport(mobs, i, world, rng, sculk, events);
        } else if bullet {
            hit_by_shulker_bullet(mobs, i, world, rng, sculk, events, born);
        }
    }
}

/// `teleportSomewhere`: five tries at a random empty cell within 8 on each
/// axis with a face to cling to (not bedrock,
/// `#shulker_does_not_teleport_to`). Returns whether it moved.
fn teleport<W: MobWorld + ?Sized>(
    mobs: &mut [Mob],
    i: usize,
    world: &W,
    rng: &mut super::Rng,
    sculk: &mut super::sculk_events::Sculk,
    events: &mut Vec<EntityEvent>,
) -> bool {
    if !mobs[i].alive() {
        return false;
    }
    let old = cell(mobs[i].pos);
    let span = (MAX_TELEPORT_DISTANCE * 2 + 1) as u32;
    for _ in 0..5 {
        let mut r = || rng.next_int(span) as i32 - MAX_TELEPORT_DISTANCE;
        let target = old + IVec3::new(r(), r(), r());
        // `getMinY`, the empty cell and the world border (the loaded area).
        if target.y <= world.min_y() || world.block(target) != Some(Block::AIR) || !world.loaded(target) {
            continue;
        }
        let Some(face) = attachable_face(world, target) else { continue };
        if world.block(target + face.offset()).is_some_and(|b| {
            use crate::datapack::game_tags::{BlockTag, block_or};
            block_or(BlockTag::ShulkerDoesNotTeleportTo, b, || b == Block::BEDROCK)
        }) {
            continue;
        }
        let from = mobs[i].pos;
        // `Shulker.teleportSomewhere`: `teleport` where it left.
        let source = crate::world::vibration::EventSource::mob(mobs[i].uid);
        sculk.post(from, crate::world::vibration::GameEvent::Teleport, source, None);
        let m = &mut mobs[i];
        m.riding = None;
        m.pos = centre(target);
        m.previous_pos = m.pos;
        let s = m.shulker.as_mut().unwrap();
        s.attach = face;
        // `entityData.set(DATA_PEEK_ID, 0)` (no sound) and
        // `setTarget(null)`; its goals stop on their next update.
        s.peek = 0;
        m.set_hostile_target(None);
        if !m.silent() {
            events.push(EntityEvent::Sound { sound: MobSound::Shulker(Cue::Teleport), pos: from });
        }
        return true;
    }
    false
}

/// `hitByShulkerBullet`: an open shulker hit by a bullet teleports, and
/// unless crowded (a 1 in 5 more chance to fail per other shulker within 8
/// of where it was, `born` ones included) leaves a new shulker of its
/// colour behind.
fn hit_by_shulker_bullet<W: MobWorld + ?Sized>(
    mobs: &mut [Mob],
    i: usize,
    world: &W,
    rng: &mut super::Rng,
    sculk: &mut super::sculk_events::Sculk,
    events: &mut Vec<EntityEvent>,
    born: &mut Vec<Mob>,
) {
    let (old, closed) = (mobs[i].pos, mobs[i].shulker.as_ref().unwrap().closed());
    if closed || !teleport(mobs, i, world, rng, sculk, events) {
        return;
    }
    let r = OTHER_SHULKER_SCAN_RADIUS + 0.5;
    let count = mobs
        .iter()
        .chain(born.iter())
        .filter(|m| m.kind == MobKind::Shulker && m.alive())
        .filter(|m| (m.pos - old).abs().cmple(DVec3::new(r, r + 0.5, r)).all())
        .count();
    let failure = (count as f32 - 1.0) / OTHER_SHULKER_LIMIT;
    if rng.next_f32() < failure {
        return;
    }
    let color = mobs[i].shulker.as_ref().unwrap().color;
    let mut baby = Mob::new(MobKind::Shulker, old, 0.0);
    baby.persistent = true;
    baby.shulker.as_mut().unwrap().color = color;
    born.push(baby);
}

#[cfg(test)]
mod tests;
