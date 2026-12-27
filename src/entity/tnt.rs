//! Primed TNT: a block-sized entity that falls, slides to a stop, flashes
//! and swells, then explodes when its fuse runs out.

use glam::DVec3;

use super::EntityEvent;
use super::trident::Owner;
use crate::knockback::TICK_RATE;
use crate::physics::{self, BlockSource, Shape};
use crate::simulation::damage::{Cause, DamageType};
use crate::world::block::Block;

/// Seconds from lighting TNT to the blast (Minecraft's 80 ticks).
pub const FUSE: f32 = 4.0;
/// Blast strength (a creeper is 3).
pub const POWER: f32 = 4.0;
/// `PrimedTnt.getDefaultGravity`, converted from blocks per tick squared.
const GRAVITY: f64 = 0.04 * TICK_RATE * TICK_RATE;
pub(crate) const SHAPE: Shape = Shape::new(0.49, 0.98);

pub struct PrimedTnt {
    /// Bottom centre.
    pub pos: DVec3,
    /// Position at the start of the last simulation step, for rendering.
    pub previous_pos: DVec3,
    pub(crate) vel: DVec3,
    /// Seconds left before it blows.
    pub fuse: f32,
    pub(crate) power: f32,
    /// `PrimedTnt.block_state`, independent of the explosion's strength.
    pub block: Block,
    /// v1.0 gap Track 8e: who lit it (`PrimedTnt.owner`): the player with
    /// flint and steel or a fire charge, a burning projectile's owner, or
    /// whoever was behind the blast that set it off; nobody for fire,
    /// redstone and dispensers. Saved as Java's `owner`.
    pub owner: Option<Owner>,
    pub(super) origin_uuid: super::holder::Uuid,
    /// v1.0 final F9: `Entity.fallDistance`, for powder snow; v1.0 round 2
    /// R1: saved (`fall_distance`).
    fall_distance: f64,
    /// v1.0 second gap round R8b: ticks until it can use a portal again
    /// (`Entity.portalCooldown`), saved as Java's `PortalCooldown`.
    pub portal_cooldown: u16,
    /// What a spectator watching it knows it by ([`super::targets::Watch`]):
    /// its place in the list moves when an earlier one goes. Not saved.
    pub(crate) watch: u32,
    /// v1.10 Track 6 (DEF-03): its score holder name, given the first time
    /// a command needs one ([`super::holder`]); saved as `uuid`.
    pub uuid: super::holder::Uuid,
    /// v1.12 Track 6: its command tags (`/tag`), saved as `tags`.
    pub tags: super::tags::Tags,
    pub map_data: super::flags::MapData,
    /// v1.0 second gap round R8b: `PrimedTnt.usedPortal`, set when it
    /// arrives through a portal (not saved, as Java's isn't): its blast
    /// spares Nether portal blocks (`USED_PORTAL_DAMAGE_CALCULATOR`).
    pub used_portal: bool,
    /// v1.1 Track 2: slid down honey this tick, for the slide's effects.
    /// Not saved.
    pub(crate) honey_sliding: bool,
}

impl PrimedTnt {
    /// A LAN client's copy: drawn only, never simulated.
    pub(super) fn replica(pos: DVec3, previous_pos: DVec3, fuse: f32) -> Self {
        Self {
            pos,
            previous_pos,
            vel: DVec3::ZERO,
            fuse,
            power: POWER,
            block: Block::TNT,
            owner: None,
            origin_uuid: Default::default(),
            fall_distance: 0.0,
            watch: super::targets::next_watch(),
            uuid: Default::default(),
            tags: Default::default(),
            map_data: Default::default(),
            portal_cooldown: 0,
            used_portal: false,
            honey_sliding: false,
        }
    }

    /// Create a moving charge with a fuse in seconds and coincident interpolation positions.
    pub fn new(pos: DVec3, vel: DVec3, fuse: f32) -> Self {
        Self {
            pos,
            previous_pos: pos,
            vel,
            fuse,
            power: POWER,
            block: Block::TNT,
            owner: None,
            origin_uuid: Default::default(),
            fall_distance: 0.0,
            watch: super::targets::next_watch(),
            uuid: Default::default(),
            tags: Default::default(),
            map_data: Default::default(),
            portal_cooldown: 0,
            used_portal: false,
            honey_sliding: false,
        }
    }

    /// v1.0 gap Track 8e: the level file's copy (`PrimedTnt`'s `fuse`,
    /// `explosion_power` and `owner`).
    pub(super) fn save(&self) -> serde_json::Value {
        use super::saved_projectiles::{owner_json, v3};
        let mut v = serde_json::json!({
            "pos": v3(self.pos),
            "motion": v3(self.vel),
            "fuse": self.fuse,
            "power": self.power,
            "block": crate::mods::content::saved::block_text(self.block),
            "owner": owner_json(self.owner),
            "fall_distance": self.fall_distance,
            "portal_cooldown": self.portal_cooldown,
            // v1.10 Track 6: the score holder's UUID, once it has one.
            "uuid": super::holder::save(self.uuid),
            // v1.12 Track 6: Java's `Tags`, once it has any.
            "tags": super::tags::save(self.tags),
        });
        self.map_data.write(&mut v);
        self.origin_uuid.write_reference(&mut v, "origin_uuid");
        v
    }

    pub(super) fn load(v: &serde_json::Value) -> Option<Self> {
        use super::saved_projectiles as s;
        let pos = s::read_v3(&v["pos"])?;
        Some(Self {
            pos,
            previous_pos: pos,
            vel: s::read_v3(&v["motion"]).unwrap_or(DVec3::ZERO),
            fuse: s::read_f32(v, "fuse", FUSE).clamp(0.0, 3276.7),
            // `Mth.clamp(explosion_power, 0, 128)`.
            power: s::read_f32(v, "power", POWER).clamp(0.0, 128.0),
            block: v["block"].as_str().and_then(crate::mods::content::saved::block_from_text).unwrap_or(Block::TNT),
            owner: s::read_owner(&v["owner"]),
            origin_uuid: super::holder::Uuid::read_reference(v, "origin_uuid"),
            fall_distance: v["fall_distance"].as_f64().filter(|f| f.is_finite()).unwrap_or(0.0).max(0.0),
            watch: super::targets::next_watch(),
            uuid: super::holder::saved(v),
            tags: super::tags::saved(v),
            map_data: super::flags::MapData::read(v),
            portal_cooldown: super::portal_travel::saved_cooldown(&v["portal_cooldown"]),
            used_portal: false,
            honey_sliding: false,
        })
    }

    /// Falls and slides; returns `false` (after queueing the blast) once
    /// the fuse has burnt down. `alive` says whether a mob is in the level,
    /// for the owner the blast names ([`blast_cause`]).
    pub(super) fn update<W: BlockSource + ?Sized>(
        &mut self,
        dt: f64,
        world: &W,
        events: &mut Vec<EntityEvent>,
        explodes: bool,
        alive: impl Fn(u32) -> Option<super::MobKind>,
        solids: &[physics::EntityBox],
    ) -> bool {
        if !self.map_data.has(super::flags::Flag::NoGravity) {
            self.vel.y -= GRAVITY * dt;
        }
        let mut delta = self.vel * dt;
        // v1.0 round 2 R1: cobwebs and powder snow (`makeStuckInBlock`).
        let (min, max) = SHAPE.aabb(self.pos);
        if let Some(stuck) = physics::stuck_multiplier(world, min, max, None) {
            delta *= stuck;
            self.vel = DVec3::ZERO;
        }
        let context = Some(physics::CollisionContext::entity(self.pos.y, self.fall_distance, false));
        let start_y = self.pos.y;
        // v1.2 Track 4 (PLY-02c): `Entity.collide` meets boats, living
        // shulkers and still happy ghasts too (`solids`).
        let on_ground =
            physics::move_box_with(world, &mut self.pos, &mut self.vel, delta, SHAPE, context, solids).on_ground;
        self.fall_distance = super::item::fallen(self.fall_distance, on_ground, start_y, self.pos.y);
        // v1.1 Track 2 (PLY-02c): honey's side slows its fall.
        if let Some(slide) = physics::honey_slide(world, self.pos, SHAPE, on_ground, self.vel / 20.0) {
            self.vel = slide * 20.0;
            self.fall_distance = 0.0;
            self.honey_sliding = true;
        }
        // PrimedTnt.tick applies Entity.getAirDrag after moving, including
        // on the ground, where the horizontal movement slows further.
        self.vel *= f64::from(0.98_f32).powf(dt * TICK_RATE);
        if on_ground {
            let drag = 0.7_f64.powf(dt * TICK_RATE);
            self.vel *= DVec3::new(drag, -0.5, drag);
        }
        // PrimedTnt.tick moves before counting down. Use ticks for the
        // subtraction so a four-second fuse fires on update 80 even
        // though the save and replica fields are seconds.
        let rate = TICK_RATE as f32;
        self.fuse = (self.fuse * rate - (dt * TICK_RATE) as f32) / rate;
        if self.fuse <= 0.0 {
            // Without `tnt_explodes` Java's `PrimedTnt.explode` does nothing
            // and the entity is simply discarded.
            if explodes {
                let (cause, credit_player) = blast_cause(self.owner, alive);
                // PrimedTnt.explode uses Entity.getY(0.0625).
                let center = self.pos + DVec3::Y * (SHAPE.height / 16.0);
                let silent = self.map_data.has(super::flags::Flag::Silent);
                events.push(if self.used_portal {
                    EntityEvent::PortalTntExplosion { center, power: self.power, cause, credit_player, silent }
                } else {
                    EntityEvent::Explosion { center, power: self.power, cause, credit_player, silent }
                });
            }
            return false;
        }
        !physics::below_world(world, self.pos)
    }

    /// v1.14 Track 19: how white it flashes and how large it has swollen,
    /// `alpha` of the way through the tick (`TntRenderer`).
    pub fn drawn(&self, alpha: f32) -> (super::model::Overlay, f32) {
        use super::model::{Overlay, tnt_flashes, tnt_swell};
        // `TntRenderer.extractRenderState`: `getFuse() - partialTicks + 1`.
        let fuse = self.fuse * 20.0 - alpha + 1.0;
        (if tnt_flashes(fuse) { Overlay::White(1.0) } else { Overlay::None }, 1.0 + tnt_swell(fuse))
    }
}

/// v1.0 gap Track 8e: primed TNT's blast (`Explosion.getDefaultDamageSource`:
/// `explosion(tnt, tnt.getOwner())`). The owner counts only while it is in
/// the level (`EntityReference.getLivingEntity`), so TNT a creeper's blast
/// set off, or a mob that has since died, names no one: "blew up"
/// (`explosion`). With an owner the blast is `player_explosion`, "was blown
/// up by" them, and the mobs a player's TNT kills are theirs
/// (`credit_player`). `mob` gives the kind of a living mob by uid.
pub fn blast_cause(owner: Option<Owner>, mob: impl Fn(u32) -> Option<super::MobKind>) -> (Cause, bool) {
    match owner {
        Some(Owner::Player(_)) => (Cause { tnt: true, ..Cause::PLAYER_EXPLOSION }.by(owner), true),
        Some(Owner::Mob(uid)) => match mob(uid) {
            Some(kind) => {
                let text = super::crystal::blown_up_by(kind);
                (Cause { tnt: true, ..Cause::new(DamageType::PlayerExplosion, text) }.by(owner), false)
            }
            None => (Cause::TNT, false),
        },
        None => (Cause::TNT, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{MobKind, PlayerId};

    /// 26.4.1 PrimedTnt: the initial 0.2F is in blocks per tick. Gravity
    /// acts before each move and air drag after it, peaking on tick four.
    #[test]
    fn primed_tnt_hops_the_same_way_on_a_full_or_chained_fuse() {
        let w = crate::physics::test_util::Grid::flat(10);
        for chained in [false, true] {
            let mut e = crate::entity::Entities::new(3);
            let mut rng = e.rng.clone();
            let angle = rng.next_f64() * f64::from(std::f32::consts::TAU);
            e.prime_tnt(glam::IVec3::new(2, 10, 3), chained, None);
            let t = &mut e.tnt[0];
            let at = DVec3::new(2.5, 10., 3.5);
            assert_eq!((t.pos, t.previous_pos), (at, at));
            assert_eq!(t.fuse * 20., if chained { (10 + rng.next_int(20)) as f32 } else { 80. });
            assert!((t.vel.y - 4.).abs() < 1e-7);
            assert!((t.vel.x + angle.sin() * 0.4).abs() < 1e-7);
            assert!((t.vel.z + angle.cos() * 0.4).abs() < 1e-7);
            let heights = [0.16, 0.2768, 0.351264, 0.38423875, 0.37655398];
            for (tick, height) in heights.into_iter().enumerate() {
                assert!(t.update(0.05, &w, &mut Vec::new(), true, |_| None, &[]));
                assert!((t.pos.y - at.y - height).abs() < 1e-7, "expected {height} above {at}, got {}", t.pos);
                if tick == 1 {
                    *t = PrimedTnt::load(&t.save()).unwrap();
                }
            }
            assert!(((t.pos - at).with_y(0.).length() - 0.09607921).abs() < 1e-7);
        }
    }

    /// v1.0 final F9: primed TNT counts its fall (`Entity.fallDistance`),
    /// so after more than 2.5 blocks powder snow's 0.9 shape holds it for
    /// the tick it lands (which resets the count), and it sinks in after.
    #[test]
    fn primed_tnt_expires_on_the_last_tick_even_across_a_reload() {
        let w = crate::physics::test_util::Grid::flat(10);
        for ticks in (10..30).chain([80]) {
            let mut t = PrimedTnt::new(DVec3::new(2.5, 10., 3.5), DVec3::ZERO, ticks as f32 / 20.);
            let mut events = Vec::new();
            for _ in 1..ticks {
                assert!(t.update(0.05, &w, &mut events, true, |_| None, &[]));
            }
            assert!(events.is_empty());
            let mut t = PrimedTnt::load(&t.save()).unwrap();
            assert_eq!(t.fuse, 0.05, "started with {ticks} ticks");
            assert!(!t.update(0.05, &w, &mut events, true, |_| None, &[]));
            assert!(matches!(events.as_slice(), [EntityEvent::Explosion { .. }]));
        }
    }

    #[test]
    fn primed_tnt_explodes_after_its_last_move_at_one_sixteenth_height() {
        let w = crate::physics::test_util::Grid::flat(10);
        for portal in [false, true] {
            let pos = DVec3::new(2.5, 14., 3.5);
            let mut t = PrimedTnt::new(pos, DVec3::X * 2., 0.05);
            t.used_portal = portal;
            let mut events = Vec::new();
            assert!(!t.update(0.05, &w, &mut events, true, |_| None, &[]));
            let center = match (portal, events.as_slice()) {
                (true, [EntityEvent::PortalTntExplosion { center, .. }])
                | (false, [EntityEvent::Explosion { center, .. }]) => *center,
                _ => panic!("unexpected final tick events: {events:?}"),
            };
            let expected = pos + DVec3::new(0.1, -0.04 + 0.98 / 16., 0.);
            assert!(center.distance(expected) < 1e-7, "{center:?}");
        }
    }

    #[test]
    fn primed_tnt_rests_a_tick_on_powder_snow_after_a_long_fall_then_sinks() {
        use crate::world::{World, block::Block, chunk::ChunkData, scaffolding::POWDER_SNOW, terrain::Generator};
        use glam::IVec3;
        use std::sync::Arc;
        let p = IVec3::new(8, 140, 8);
        let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        w.set_block(p - IVec3::Y, Block::STONE);
        w.set_block(p, POWDER_SNOW);
        let fall = |from: f64| {
            let mut t = PrimedTnt::new(p.as_dvec3() + DVec3::new(0.5, from, 0.5), DVec3::ZERO, 100.0);
            let mut ys = Vec::new();
            for _ in 0..60 {
                t.update(0.05, &w, &mut Vec::new(), true, |_| None, &[]);
                ys.push(t.pos.y - p.y as f64);
            }
            ys
        };
        let snow_top = f64::from(0.9_f32);
        let long = fall(6.0);
        let rested = long.iter().filter(|&&y| (y - snow_top).abs() < 1e-4).count();
        assert_eq!(rested, 1, "one tick on the 0.9 shape: {long:?}");
        assert!(long.last().unwrap().abs() < 1e-4, "then down to the stone: {long:?}");
        let short = fall(1.5);
        assert!(short.iter().all(|&y| (y - snow_top).abs() > 1e-4), "a short fall never rests: {short:?}");
        assert!(short.last().unwrap().abs() < 1e-4);
    }

    #[test]
    fn the_blast_names_whoever_lit_the_tnt_while_they_are_in_the_level() {
        let none = |_| None;
        assert_eq!(blast_cause(None, none), (Cause::TNT, false));
        let (cause, credit) = blast_cause(Some(Owner::Player(PlayerId::HOST)), none);
        assert_eq!(
            (cause.kind, cause.text, cause.tnt, credit),
            (DamageType::PlayerExplosion, "was blown up by a player", true, true)
        );
        assert_eq!(cause.by, Some(Owner::Player(PlayerId::HOST)));
        let skeleton = |uid| (uid == 7).then_some(MobKind::Skeleton);
        let (cause, credit) = blast_cause(Some(Owner::Mob(7)), skeleton);
        assert_eq!(
            (cause.kind, cause.text, cause.tnt, credit),
            (DamageType::PlayerExplosion, "was blown up by a skeleton", true, false)
        );
        // The owner is gone (a creeper is discarded after its blast).
        assert_eq!(blast_cause(Some(Owner::Mob(8)), skeleton), (Cause::TNT, false));
        assert_eq!(crate::entity::crystal::blown_up_by(MobKind::Enderman), "was blown up by an enderman");
        assert_eq!(crate::entity::crystal::blown_up_by(MobKind::Zombie), "was blown up by a zombie");
        assert!(std::ptr::eq(
            crate::entity::crystal::blown_up_by(MobKind::Zombie),
            crate::entity::crystal::blown_up_by(MobKind::Zombie)
        ));
    }

    /// v1.0 round 2 R1: a save mid-fall keeps the TNT's motion and fall
    /// distance (Java's `Motion` and `fall_distance`).
    #[test]
    fn primed_tnt_keeps_its_fall_across_a_save() {
        let mut t = PrimedTnt::new(DVec3::new(0.5, 80.0, 0.5), DVec3::new(0.1, -0.6, 0.0), 2.0);
        t.fall_distance = 4.75;
        let loaded = PrimedTnt::load(&t.save()).unwrap();
        assert_eq!((loaded.vel, loaded.fall_distance), (t.vel, 4.75));
        let mut older = t.save();
        older.as_object_mut().unwrap().remove("fall_distance");
        assert_eq!(PrimedTnt::load(&older).unwrap().fall_distance, 0.0);
    }
}
