//! Arrows: ballistic projectiles that stick in blocks. Skeleton arrows hurt
//! the player; the player's own arrows hurt mobs and can be picked back up.

use super::passengers::VehicleRoots;
use glam::{DVec3, IVec3, Vec3};

use super::projectile_tick::ProjectileTick;
use super::{EntityEvent, Mob, PlayerId, Rng, Target, minecart::Minecart, trident::Owner};
use crate::physics::BlockSource;

const SPEED: f64 = 22.0;
/// Speed of an arrow from a fully drawn bow (Minecraft's 3 blocks a tick).
pub const BOW_SPEED: f64 = 55.0;
/// Damage of a fully drawn bow's arrow before the critical bonus.
const BOW_DAMAGE: f64 = 6.0;
const GRAVITY: f64 = 20.0;
/// Seconds a stuck arrow stays before vanishing, and a flying arrow lives.
const STUCK_TIME: f32 = 8.0;
const PLAYER_STUCK_TIME: f32 = 60.0;
const MAX_FLIGHT: f32 = 10.0;
/// Longest move per collision check (blocks), so arrows can't skip a block.
const STEP: f64 = 0.2;

pub struct Arrow {
    /// True even for an empty tipped arrow (no potion component).
    pub tipped: bool,
    pub potion: Option<crate::potion::Potion>,
    /// v1.14 Track 6: the stack it was, where that has components of its
    /// own (`AbstractArrow.pickupItemStack`): its contents and what is
    /// picked up again.
    pub own: Option<crate::inventory::Stack>,
    pub custom_effect: Option<(crate::simulation::effects::Effect, u8, u32)>,
    /// v0.15 Track D: a spectral arrow (`SpectralArrow`), which gives what
    /// it hits Glowing for 200 ticks and picks up as a spectral arrow.
    pub spectral: bool,
    pub(crate) spectral_duration: u32,
    pub(crate) creative_only: bool,
    pub pos: DVec3,
    /// Position at the start of the last simulation step, for rendering.
    pub previous_pos: DVec3,
    pub(crate) vel: DVec3,
    /// Direction it points (kept once stuck).
    pub dir: Vec3,
    pub(crate) age: f32,
    pub(crate) stuck: bool,
    /// Shot by the player: hits mobs instead of the player.
    pub from_player: bool,
    /// The actual player who fired this arrow, independent of pickup rights.
    pub owner: Option<PlayerId>,
    /// The mob that shot it (`uid`), if any.
    pub shooter: Option<u32>,
    pub(super) origin_uuid: super::holder::Uuid,
    /// The breeze that turned it back, which it can't hit again; not saved.
    pub deflector: Option<u32>,
    /// A player's arrow in a world with PvP on: it can hit other players.
    pub pvp: bool,
    /// Death message for players hit by this projectile.
    cause: crate::simulation::damage::Cause,
    /// The player can collect it once stuck (not arrows shot in creative).
    pub pickup: bool,
    /// A fully drawn shot: deals a random bonus on hit.
    pub critical: bool,
    /// The bow's enchantments: power, punch and flame; a crossbow's piercing.
    pub enchants: crate::enchant::Enchants,
    /// v1.0 gap Track 8: ticks of fire besides Flame's (`remainingFireTicks`),
    /// from a perched dragon's scales (`AbstractDragonSittingPhase.onHurt`)
    /// and (Track 8b) fire and lava it passes; water and rain put it out.
    /// Saved with the arrow (v1.0 gap Track 8e), as Java's `Fire`.
    pub(crate) fire: u16,
    /// v1.0 gap Track 8b: water or rain put out its fire, Flame's too
    /// (Java's Flame is `igniteForSeconds(100)` at the shot, which
    /// `clearFire` ends like any other).
    doused: bool,
    /// v1.0 gap Track 8b: Java's `yRot` and `xRot` (degrees: yaw from
    /// `atan2(x, z)`, pitch up from level), which ease a fifth of the way
    /// toward the motion each tick in flight and turn 170 to 190° on a
    /// bounce; [`Arrow::dir`] points along them. `None` until the first
    /// tick, when they take the launch motion (`Projectile.shoot`).
    rot: Option<(f32, f32)>,
    /// Mobs (`Mob::uid`) this piercing arrow already passed through.
    pierced: Vec<u32>,
    /// v1.4: the mobs a piercing arrow killed (`piercedAndKilledEntities`; not saved).
    killed: Vec<crate::session::events::Subject>,
    /// Vehicles and decorations ([`ArrowTarget::key`]) it passed through.
    pierced_other: Vec<u64>,
    /// v0.15 Track A: a mob's arrow shot Java's way (a pillager's crossbow,
    /// an illusioner's bow): `AbstractArrow`'s base damage times its speed
    /// in blocks a tick, rounded up, instead of the older mob arrow's
    /// estimate.
    pub java_base: Option<f64>,
    /// v1.1 Track 3: shot from a crossbow (`CrossbowItem.createProjectile`'s
    /// `setSoundEvent(CROSSBOW_HIT)`): it hits with `item.crossbow.hit`
    /// rather than `entity.arrow.hit`. Saved as Java's `SoundEvent`.
    pub crossbow: bool,
    /// v1.0 final Track F2: ticks until it can use a portal again
    /// (`Entity.portalCooldown`; not saved).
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
    /// v1.14 Track 19: `AbstractArrow.shakeTime`: the ticks it still shivers
    /// after hitting a block, during which nobody can pick it up. Saved as
    /// Java's `shake`, written only while it runs.
    pub shake: f32,
    /// v1.14 Track 19: [`Arrow::dir`] when the last tick began, for
    /// rendering; zero for one that has seen no tick.
    pub(super) previous_dir: Vec3,
}

/// `AbstractArrow.onHitBlock`'s `shakeTime`.
const SHAKE_TICKS: f32 = 7.0;

/// Something other than a mob an arrow can hit: a minecart, boat or
/// cushion (by id) or a decoration (by index this tick).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Struck {
    Cart(u32),
    Decor(usize),
}

/// The direct projectile of a vehicle or decoration hit. An arrow's
/// velocity is in blocks per second, before the hit slows or removes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProjectileHit {
    Arrow { spectral: bool, burning: bool, motion: DVec3 },
    SmallFireball,
}

impl ProjectileHit {
    pub(super) fn burning(self) -> bool {
        match self {
            Self::Arrow { burning, .. } => burning,
            Self::SmallFireball => true,
        }
    }
}

/// A vehicle or decoration's box for arrows this tick. `mob_proof`: it takes no
/// harm from a mob's arrow (paintings, item frames and armor stands with
/// mobGriefing off), which bounces back off it.
#[derive(Clone, Debug)]
pub(super) struct ArrowTarget {
    pub struck: Struck,
    /// Stays the same from tick to tick, for piercing arrows.
    pub key: u64,
    /// Players riding it: their own arrows pass it (`Projectile.canHitEntity`).
    pub riders: [Option<PlayerId>; 2],
    pub min: DVec3,
    pub max: DVec3,
    pub mob_proof: bool,
    pub mannequin: Option<MannequinHits>,
}

/// Decoration damage is committed after the projectile pass. Later arrows
/// can bounce off a survivor, but must pass through a dead mannequin.
#[derive(Clone, Debug)]
pub(super) struct MannequinHits {
    pub invulnerable: bool,
    pub state: std::cell::Cell<super::decor::MannequinHealth>,
}

impl MannequinHits {
    fn alive(&self) -> bool {
        self.state.get().health > 0.
    }

    fn accepts(&self, amount: f32, cause: crate::simulation::damage::Cause) -> bool {
        use crate::simulation::damage::DamageTag;
        if self.invulnerable && !cause.creative_player && !cause.is(DamageTag::BypassesInvulnerability) {
            return false;
        }
        let mut state = self.state.get();
        if state.hurt(amount, cause) == super::decor::Effect::Refused {
            return false;
        }
        self.state.set(state);
        true
    }
}

impl Arrow {
    /// v1.4: `AbstractArrow.onHitEntity`'s `KILLED_BY_ARROW`: the mob just
    /// killed, or, from an arrow that pierces, all it has killed so far.
    fn report_kill(&mut self, mob: &mut super::Mob, killed: bool, pierces: bool) {
        let Some(owner) = self.owner.filter(|_| self.from_player) else { return };
        if killed {
            self.killed.push(mob.subject());
        }
        if killed || pierces && !self.killed.is_empty() {
            let weapon = if self.crossbow { crate::item::Item::CROSSBOW } else { crate::item::Item::BOW };
            let fact = crate::session::events::Trigger::KilledByArrow.item(crate::inventory::Stack::new(weapon, 1));
            mob.reports.push((owner, crate::session::events::Fact { others: self.killed.clone(), ..fact }));
        }
    }

    /// An arrow from `from` aimed to arc onto `target`, with a little spread.
    pub fn aimed(
        from: DVec3,
        target: DVec3,
        cause: impl Into<crate::simulation::damage::Cause>,
        rng: &mut Rng,
    ) -> Self {
        let d = target - from;
        // Lead the drop: over flight time t the arrow sinks g t² / 2.
        let t = d.length() / SPEED;
        let aim = d + DVec3::Y * (0.5 * GRAVITY * t * t);
        let spread = DVec3::new(rng.range(-1.0, 1.0) as f64, rng.range(-1.0, 1.0) as f64, rng.range(-1.0, 1.0) as f64);
        let vel = (aim.normalize_or(DVec3::X) + spread * 0.03) * SPEED;
        Self {
            pos: from,
            previous_pos: from,
            vel,
            dir: vel.normalize().as_vec3(),
            from_player: false,
            owner: None,
            cause: cause.into(),
            ..Self::shot(from, vel, 0.0, false)
        }
    }

    /// v1.0 gap Track 8e: the level file's copy (`AbstractArrow`'s save:
    /// `inGround`, `pickup`, `crit`, the potion contents and enchantments,
    /// with `Fire`). The pierced list and a breeze's deflection aren't
    /// saved, as in Java.
    pub(super) fn save(&self) -> serde_json::Value {
        use super::saved_projectiles::v3;
        let mut v = serde_json::json!({
            "pos": v3(self.pos),
            "motion": v3(self.vel),
            "dir": [self.dir.x, self.dir.y, self.dir.z],
            "rot": self.rot.map(|(y, x)| [y, x]),
            "age": self.age,
            "stuck": self.stuck,
            "tipped": self.tipped,
            "potion": self.potion.map(|p| p.info().id),
            "effect": self.custom_effect.map(|(e, amp, ticks)| serde_json::json!([e.id(), amp, ticks])),
            "spectral": self.spectral,
            "spectral_duration": self.spectral_duration,
            "creative_only": self.creative_only,
            "from_player": self.from_player,
            "owner": self.owner.map(|p| p.0),
            "shooter": self.shooter,
            "pvp": self.pvp,
            "cause": self.cause.text,
            "pickup": self.pickup,
            "critical": self.critical,
            "enchants": self.enchants.0.to_string(),
            "fire": self.fire,
            "doused": self.doused,
            "java_base": self.java_base,
            // R9: Java's `PortalCooldown`.
            "portal_cooldown": self.portal_cooldown,
            // v1.1 Track 3: Java's `SoundEvent`.
            "sound": self.hit_cue().event(),
            // v1.10 Track 6: the score holder's UUID, once it has one.
            "uuid": super::holder::save(self.uuid),
            // v1.12 Track 6: Java's `Tags`, once it has any.
            "tags": super::tags::save(self.tags),
        });
        self.map_data.write(&mut v);
        self.origin_uuid.write_reference(&mut v, "origin_uuid");
        super::brew::save(self.own, &mut v);
        if self.shake > 0.0 {
            v["shake"] = (self.shake.ceil() as u8).into();
        }
        v
    }

    /// v1.1 Track 3: `AbstractArrow.soundEvent`, which `onHitEntity` and
    /// (as `getHitGroundSoundEvent`) `onHitBlock` play: `CROSSBOW_HIT` for
    /// a crossbow's arrow, else `getDefaultHitGroundSoundEvent`'s
    /// `ARROW_HIT`.
    pub fn hit_cue(&self) -> crate::event_cues::Cue {
        if self.crossbow { crate::event_cues::Cue::CrossbowHit } else { crate::event_cues::Cue::ArrowHit }
    }

    /// The hit sound at `pos` (`playSound(soundEvent, 1, 1.2 / (r × 0.2 +
    /// 0.9))`, the arrow's `NEUTRAL`).
    fn hit_sound(&self, pos: DVec3, events: &mut Vec<EntityEvent>) {
        if !self.map_data.has(super::flags::Flag::Silent) {
            events.push(EntityEvent::Sound { sound: super::MobSound::Event(self.hit_cue()), pos });
        }
    }

    /// A saved or replicated custom effect, `[id, amplifier, ticks]`.
    pub fn replica_effect(v: &serde_json::Value) -> Option<(crate::simulation::effects::Effect, u8, u32)> {
        let e = v.as_array()?;
        let effect = crate::simulation::effects::Effect::from_id(e.first()?.as_str()?)?;
        Some((effect, u8::try_from(e.get(1)?.as_u64()?).ok()?, u32::try_from(e.get(2)?.as_u64()?).ok()?))
    }

    /// R9: Java's `yRot` (degrees): the eased rotation once it has flown,
    /// else its motion's (`Projectile.shoot`).
    pub(super) fn java_yaw(&self) -> f32 {
        self.rot.map_or_else(|| rotation_of(self.vel).0, |r| r.0)
    }

    pub(super) fn load(v: &serde_json::Value) -> Option<Self> {
        use super::saved_projectiles as s;
        use crate::simulation::damage::Cause;
        let pos = s::read_v3(&v["pos"])?;
        let vel = s::read_v3(&v["motion"]).unwrap_or(DVec3::ZERO);
        let dir = s::read_v3(&v["dir"]).map_or(vel.normalize_or(DVec3::X), |d| d.normalize_or(DVec3::X));
        let num = |key: &str| v[key].as_u64().and_then(|n| u32::try_from(n).ok());
        let custom_effect = Self::replica_effect(&v["effect"]);
        let rot = saved_rotation(&v["rot"]);
        Some(Self {
            watch: super::targets::next_watch(),
            uuid: super::holder::saved(v),
            tags: super::tags::saved(v),
            map_data: super::flags::MapData::read(v),
            shake: v["shake"].as_u64().map_or(0.0, |n| (n as f32).min(SHAKE_TICKS)),
            previous_dir: Vec3::ZERO,
            portal_cooldown: super::portal_travel::saved_cooldown(&v["portal_cooldown"]),
            tipped: v["tipped"].as_bool().unwrap_or(false),
            potion: v["potion"].as_str().and_then(crate::potion::Potion::from_id),
            own: super::brew::saved(v),
            custom_effect,
            spectral: v["spectral"].as_bool().unwrap_or(false),
            spectral_duration: v["spectral_duration"]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .unwrap_or(crate::simulation::effects::SPECTRAL_GLOWING_TICKS),
            creative_only: v["creative_only"].as_bool().unwrap_or(false),
            pos,
            previous_pos: pos,
            vel,
            dir: dir.as_vec3(),
            age: s::read_f32(v, "age", 0.0).max(0.0),
            stuck: v["stuck"].as_bool().unwrap_or(false),
            from_player: v["from_player"].as_bool().unwrap_or(false),
            owner: num("owner").map(PlayerId),
            shooter: num("shooter"),
            origin_uuid: super::holder::Uuid::read_reference(v, "origin_uuid"),
            deflector: None,
            pvp: v["pvp"].as_bool().unwrap_or(false),
            cause: v["cause"].as_str().and_then(Cause::saved).unwrap_or(Cause::ARROW),
            pickup: v["pickup"].as_bool().unwrap_or(false),
            critical: v["critical"].as_bool().unwrap_or(false),
            enchants: crate::enchant::Enchants(v["enchants"].as_str().and_then(|e| e.parse().ok()).unwrap_or(0)),
            fire: s::read_fire(v),
            doused: v["doused"].as_bool().unwrap_or(false),
            rot,
            pierced: Vec::new(),
            killed: Vec::new(),
            pierced_other: Vec::new(),
            java_base: v["java_base"].as_f64().filter(|b| b.is_finite()),
            // v1.1 Track 3: Java's `SoundEvent`; older saves have none.
            crossbow: v["sound"].as_str() == Some(crate::event_cues::Cue::CrossbowHit.event()),
        })
    }

    /// An arrow loosed by the player from `eye` along `dir` with bow
    /// `power` 0..1.
    pub fn shot(eye: DVec3, dir: DVec3, power: f32, pickup: bool) -> Self {
        let dir = dir.normalize_or(DVec3::X);
        let vel = dir * BOW_SPEED * power as f64;
        Self {
            watch: super::targets::next_watch(),
            uuid: Default::default(),
            tags: Default::default(),
            map_data: Default::default(),
            shake: 0.0,
            previous_dir: Vec3::ZERO,
            portal_cooldown: 0,
            tipped: false,
            potion: None,
            own: None,
            custom_effect: None,
            spectral: false,
            spectral_duration: crate::simulation::effects::SPECTRAL_GLOWING_TICKS,
            creative_only: false,
            pos: eye + dir * 0.3,
            previous_pos: eye + dir * 0.3,
            vel,
            dir: dir.as_vec3(),
            age: 0.0,
            stuck: false,
            from_player: true,
            owner: Some(PlayerId::HOST),
            shooter: None,
            origin_uuid: Default::default(),
            deflector: None,
            pvp: false,
            cause: crate::simulation::damage::Cause::ARROW,
            pickup,
            critical: power >= 1.0,
            enchants: Default::default(),
            fire: 0,
            doused: false,
            rot: None,
            pierced: Vec::new(),
            killed: Vec::new(),
            pierced_other: Vec::new(),
            java_base: None,
            crossbow: false,
        }
    }

    /// A recoverable dispenser arrow has no player owner. `vel` is its launch velocity in
    /// blocks per second (Java's 1.1 blocks per game tick plus the dispenser's inaccuracy).
    pub fn dispensed(pos: DVec3, vel: DVec3) -> Self {
        let mut arrow = Self::shot(pos, vel, 0.0, true);
        arrow.pos = pos;
        arrow.previous_pos = pos;
        arrow.vel = vel;
        arrow.critical = false;
        arrow.from_player = false;
        arrow.owner = None;
        arrow
    }

    /// A mob's arrow loosed Java's way from `from` at `vel` blocks a second
    /// (`Projectile.shoot` already applied), with base damage 2.
    pub fn mob_shot(from: DVec3, vel: DVec3, cause: crate::simulation::damage::Cause, shooter: u32) -> Self {
        let mut arrow = Self::shot(from, vel, 0.0, false);
        arrow.pos = from;
        arrow.previous_pos = from;
        arrow.vel = vel;
        arrow.dir = vel.normalize_or(DVec3::X).as_vec3();
        arrow.critical = false;
        arrow.from_player = false;
        arrow.owner = None;
        arrow.shooter = Some(shooter);
        arrow.cause = cause;
        arrow.java_base = Some(2.0);
        arrow
    }

    /// A mob arrow's damage at `speed` blocks a second: Java's
    /// `ceil(speed per tick * base damage)` for [`Arrow::mob_shot`] arrows.
    fn mob_damage(&self, speed: f64) -> u32 {
        match self.java_base {
            Some(base) => (speed / crate::knockback::TICK_RATE * base * self.power_factor())
                .clamp(0., f64::from(i32::MAX))
                .ceil() as u32,
            None => (speed / SPEED * 3.0 * self.power_factor()).ceil() as u32,
        }
    }

    /// Some mobs still fire `aimed` arrows without a Java base damage.
    /// Keep testing collisions and using their launch damage after the
    /// shooter has left the level. Only a local uid can exclude a mob.
    fn mob_shot_damage(&self) -> bool {
        self.shooter.is_some() || !self.from_player && self.origin_uuid.is_some()
    }

    /// `AbstractArrow.onHitEntity`: a command's base damage is per block
    /// per tick. Use it against living targets and vehicles alike.
    fn hit_damage(&self, speed: f64, rng: &mut Rng) -> f32 {
        let damage = if self.java_base.is_some() || self.mob_shot_damage() {
            self.mob_damage(speed)
        } else {
            (speed / BOW_SPEED * BOW_DAMAGE * self.power_factor()).ceil() as u32
        }
        .min(i32::MAX as u32);
        // Java 26.4.1 rolls through half the rounded damage plus one,
        // inclusive, then caps the sum at Integer.MAX_VALUE.
        let bonus = if self.critical { rng.next_int(damage / 2 + 2) } else { 0 };
        (damage + bonus).min(i32::MAX as u32) as f32
    }

    /// Power's or Punch's level, which count only on a projectile in
    /// `#arrows` (the enchantments' `direct_attacker` condition): arrows
    /// and spectral arrows, unless a pack takes one out (v1.8 Track 2).
    fn arrows_level(&self, e: crate::enchant::Enchantment) -> u8 {
        use crate::datapack::game_tags::{EntityTag, entity_id};
        let id = if self.spectral { "spectral_arrow" } else { "arrow" };
        if entity_id(EntityTag::Arrows, id) == Some(false) { 0 } else { self.enchants.level(e) }
    }

    /// Power raises Java's base arrow damage of 2 by 0.5 per level + 0.5.
    fn power_factor(&self) -> f64 {
        let power = self.arrows_level(crate::enchant::Enchantment::Power) as f64;
        if power > 0.0 { (2.5 + 0.5 * power) / 2.0 } else { 1.0 }
    }

    /// Moves the arrow; returns `false` once it should be removed.
    pub(super) fn update<W: super::MobWorld + ?Sized>(
        &mut self,
        tick: &mut ProjectileTick<'_, W>,
        others: &[ArrowTarget],
        mut boss: Option<&mut super::dragon::Targets<'_>>,
    ) -> bool {
        let (dt, world, ctx, mobs, rng, events) =
            (tick.dt, tick.world, tick.ctx, &mut *tick.mobs, &mut *tick.rng, &mut *tick.events);
        self.age += dt as f32;
        // v1.14 Track 19: `AbstractArrow.tick` counts `shakeTime` down first.
        self.shake = (self.shake - (dt * 20.0) as f32).max(0.0);
        // `AbstractArrow.tick`: `isInWaterOrRain` puts the fire out.
        if in_water_or_rain(world, self.pos, ARROW_HALF, ARROW_HEIGHT) {
            self.douse();
        }
        if self.stuck {
            // `applyEffectsFromBlocks` each tick in the ground: the part of
            // its box out of the block can touch fire, lava or water.
            self.touch_blocks(world, self.pos, self.pos);
            // AbstractArrow.startFalling resets life. The time in the
            // block must not count toward the next flight's limit.
            if !world.block(self.pos.floor().as_ivec3()).is_some_and(|b| b.stops_flight()) {
                self.stuck = false;
                self.age = 0.0;
                self.vel = DVec3::ZERO;
                return true;
            }
            // Arrow.tick clears potion contents at 600 in-ground ticks.
            if self.age >= 30.0 - 1e-3 && self.is_filled() {
                self.own = None;
                self.potion = None;
                self.custom_effect = None;
                self.tipped = false;
            }
            // An ownerless command arrow has Java's full 1200-tick life
            // even if it can't be picked up.
            let long_lived = self.from_player || self.pickup || (self.java_base.is_some() && self.shooter.is_none());
            return self.age < if long_lived { PLAYER_STUCK_TIME } else { STUCK_TIME };
        }
        // `AbstractArrow.tick`: the look eases toward the motion before it moves.
        self.turn_toward_motion();
        if !self.map_data.has(super::flags::Flag::NoGravity) {
            self.vel.y -= GRAVITY * dt;
        }
        let delta = self.vel * dt;
        let start = self.pos;
        let steps = (delta.length() / STEP).ceil().max(1.0) as u32;
        // `Entity.baseTick` (in flight only) burns the fire down a tick at a time.
        self.fire = self.fire.saturating_sub((dt * 20.0).round() as u16);
        for _ in 0..steps {
            let from = self.pos;
            let step = delta / steps as f64;
            self.pos += step;
            // `stepMoveAndHit`: `applyEffectsFromBlocks` along the move,
            // before what it hits.
            self.touch_blocks(world, from, self.pos);
            // A block the step crosses (even at a corner) stops the arrow,
            // and hides anything behind it.
            let block = first_solid(world, from, step);
            let reach = block.unwrap_or(1.0);
            if self.from_player || self.pickup || self.mob_shot_damage() || self.java_base.is_some() {
                // Whatever the step enters first: a mob, or a crystal or
                // dragon part (fractions of the step).
                let mob = mobs
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| {
                        m.alive()
                            && self.shooter != Some(m.uid)
                            && self.deflector != Some(m.uid)
                            && !self.pierced.contains(&m.uid)
                    })
                    .filter_map(|(i, m)| {
                        let (min, max) = m.aabb();
                        crate::physics::ray_aabb(from, step, min, max).filter(|&t| t <= reach).map(|t| (i, t))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                let boss_hit = boss.as_deref().and_then(|b| b.raycast(from, step, reach));
                // `AbstractArrow.onHitEntity` on a vehicle, cushion or
                // decoration nearer than any mob or dragon part: it takes the
                // arrow's damage and the arrow is gone, unless it pierces.
                let pierce = usize::from(self.enchants.level(crate::enchant::Enchantment::Piercing));
                let other = others
                    .iter()
                    // Java 26.4.1 Entity.canBeHitByProjectile requires isAlive before a hit is selected.
                    .filter(|o| o.mannequin.as_ref().is_none_or(MannequinHits::alive))
                    .filter(|o| !self.pierced_other.contains(&o.key))
                    // `Projectile.canHitEntity`: not the vehicle carrying the shooter.
                    .filter(|o| !(self.from_player && self.owner.is_some() && o.riders.contains(&self.owner)))
                    .filter(|o| {
                        let Struck::Cart(id) = o.struck else { return true };
                        self.shooter.is_none_or(|uid| !mobs.iter().any(|m| m.uid == uid && m.riding == Some(id)))
                    })
                    .filter_map(|o| {
                        crate::physics::ray_aabb(from, step, o.min, o.max).filter(|&t| t <= reach).map(|t| (o, t))
                    })
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                'hit: {
                    if let Some((o, t)) = other
                        && mob.is_none_or(|(_, m)| t < m)
                        && boss_hit.as_ref().is_none_or(|(_, b)| t < *b)
                    {
                        // v1.1 Track 6 (AUT-01b): `onHit` posts at the hit
                        // location whatever `onHitEntity` makes of it.
                        events.push(landed(from + step * t));
                        if o.mob_proof && self.shooter.is_some() {
                            // `hurtOrSimulate` refused: the arrow bounces back off it
                            // (`deflect(REVERSE, .., 0.2)`, a tenth of its speed), from
                            // outside its box so it doesn't hit it again.
                            self.pos = from;
                            return self.bounce(rng, events);
                        }
                        // Piercing counts every entity passed through, mobs or not.
                        if pierce > 0 {
                            if self.pierced.len() + self.pierced_other.len() > pierce {
                                return false;
                            }
                            self.pierced_other.push(o.key);
                        }
                        let damage = if self.mob_shot_damage() && self.java_base.is_none() {
                            (self.vel.length() / SPEED * 3.0).ceil() as f32
                        } else {
                            self.hit_damage(self.vel.length(), rng)
                        };
                        let owner = if self.from_player { self.owner } else { None };
                        if let Some(hits) = &o.mannequin
                            && !hits.accepts(damage, arrow_cause(owner, ctx))
                        {
                            self.pos = from;
                            return self.bounce(rng, events);
                        }
                        events.push(EntityEvent::EntityShot {
                            struck: o.struck,
                            pos: from + step * t,
                            damage,
                            projectile: ProjectileHit::Arrow {
                                spectral: self.spectral,
                                burning: self.burning(),
                                motion: self.vel,
                            },
                            owner: owner_of(owner, self.shooter),
                        });
                        // v1.1 Track 3: `onHitEntity`'s `playSound(soundEvent, ..)`.
                        self.hit_sound(from + step * t, events);
                        if pierce == 0 {
                            return false;
                        }
                        break 'hit;
                    }
                    if let Some((hit, t)) = boss_hit.filter(|&(_, t)| mob.is_none_or(|(_, m)| t < m))
                        && let Some(boss) = boss.as_deref_mut()
                    {
                        events.push(landed(from + step * t).on_boss(hit));
                        let damage = self.hit_damage(self.vel.length(), rng);
                        // `AbstractArrow.onHitEntity`: the damage source's
                        // entity is the owner (a dispenser's arrow has
                        // none), and only a player's arrow takes health; a
                        // skeleton's lands and is gone.
                        let by = if self.from_player { self.owner } else { None };
                        // v1.0 gap Track 8b: a mob's arrow names its mob in
                        // a crystal's blast.
                        let shooter = self
                            .shooter
                            .and_then(|uid| mobs.iter().find(|m| m.uid == uid && m.alive()).map(|m| m.kind));
                        let mut blow = super::dragon::Blow::arrow(damage, by.is_some()).blamed_on(shooter);
                        blow.creative = arrow_cause(by, ctx).creative_player;
                        // v1.0 gap Track 8: a perched dragon's scales set the
                        // arrow alight for a second (`igniteForSeconds(1)`).
                        let scorched = boss.scorches(hit, blow);
                        if boss.strike(hit, blow, by) {
                            self.hit_sound(self.pos, events);
                            return false;
                        }
                        if scorched {
                            self.fire = self.fire.max(20);
                        }
                        // Refused (a perched dragon's scales, or a dying
                        // dragon, which nothing hurts): `deflect(REVERSE,
                        // .., 0.2)` sends it back at a tenth of its speed,
                        // from outside the part (Java leaves it where it met
                        // the box) so it doesn't meet it again.
                        self.pos = from;
                        return self.bounce(rng, events);
                    }
                    if let Some((i, t)) = mob {
                        let mob = &mut mobs[i];
                        // `hitTargetOrDeflectSelf`: a deflecting breeze
                        // takes no `onHit`, so posts nothing.
                        let deflects = super::breeze::deflects(mob.kind, false);
                        if !deflects {
                            events.push(landed(from + step * t).on_mob(mob));
                        }
                        if self.from_player
                            && mob.allay.as_ref().is_some_and(|s| s.player == self.owner && self.owner.is_some())
                        {
                            return false;
                        }
                        // `Breeze.deflection`: `ProjectileDeflection.REVERSE` before any damage.
                        if deflects {
                            self.vel *= -0.5;
                            self.turn_back(rng);
                            self.deflector = Some(mob.uid);
                            super::breeze::deflect_sound(mob.kind, mob.pos, events);
                            return true;
                        }
                        // `EnderMan.hurtServer` refuses a projectile and teleports
                        // away (unless riding), and `projectileReceivesSideEffectsOnHit`
                        // is false for it: the arrow flies on, and (v1.0 gap Track 8c)
                        // a burning one has already set it alight (`igniteForSeconds(5)`
                        // comes before the hurt, and nothing puts the fire back).
                        if dodges_projectiles(mob) {
                            mob.teleport_pending = true;
                            if self.burning() {
                                mob.ignite(5.0);
                            }
                        } else {
                            use crate::enchant::Enchantment;
                            // `AbstractArrow.onHitEntity`: a piercing arrow passes through
                            // `pierce level + 1` mobs, and the next one discards it unhurt.
                            if pierce > 0 {
                                if self.pierced.len() + self.pierced_other.len() > pierce {
                                    return false;
                                }
                                self.pierced.push(mob.uid);
                            }
                            let speed = self.vel.length();
                            let damage = self.hit_damage(speed, rng);
                            // Punch adds 0.6 blocks/tick of shove per level.
                            let punch = 1.0 + 3.0 * self.arrows_level(Enchantment::Punch) as f64;
                            let push = DVec3::new(self.vel.x, 0.0, self.vel.z).normalize_or_zero() * 4.0 * punch
                                + DVec3::Y * 4.0;
                            // v1.0 gap Track 8c: `hurtOrSimulate` refused (a charging
                            // or armored Wither, a shut shulker, a digging warden, a
                            // lit sulfur cube...): `onHitEntity` puts back the fire it
                            // lit and the arrow bounces back off the mob
                            // (`deflect(REVERSE, .., 0.2)`, a tenth of its speed), from
                            // outside its box so it doesn't meet it again, with no
                            // knockback, potion or kill credit.
                            // v1.13 Track 5: a mob's arrow deals its own damage below.
                            match (self.shooter, self.owner) {
                                (Some(uid), _) => {
                                    let by = crate::entity::trident::Owner::Mob(uid);
                                    mob.expect_hit_of(damage, "arrow", Some(by));
                                }
                                (None, by) => mob.expect_hit("arrow", by.map(crate::entity::trident::Owner::Player)),
                            }
                            let cause = arrow_cause(self.owner, ctx);
                            if refuses_arrow(mob, damage, cause) {
                                self.pos = from;
                                return self.bounce(rng, events);
                            }
                            if self.burning() {
                                mob.ignite(5.0);
                            }
                            if self.from_player {
                                match self.owner {
                                    Some(owner) => mob.player_hit_by(owner),
                                    None => mob.player_hit(),
                                }
                            }
                            // v1.1 Track 3: `onHitEntity`'s `playSound(soundEvent, ..)`
                            // once the hurt took.
                            self.hit_sound(self.pos, events);
                            if let Some(attacker) = self.shooter {
                                self.effects_on_mob(mob, rng);
                                // v1.8 Track 1: the arrow as the hit's direct
                                // entity, the shooter behind it.
                                let words = if self.spectral { "spectral arrow" } else { "arrow" };
                                mob.striker = Some(crate::entity::loot_context::Striker {
                                    direct: Some(crate::entity::loot_context::Direct::Projectile(
                                        words,
                                        Some(self.hit_shot()),
                                    )),
                                    ..crate::entity::loot_context::Striker::mob(attacker, "arrow")
                                });
                                // Resolve through the shared mob-on-mob path so
                                // retaliation and loot attribution retain the shooter.
                                events.push(EntityEvent::MobHit {
                                    target: mob.uid,
                                    attacker,
                                    damage,
                                    knockback: push,
                                    melee: false,
                                });
                                return false;
                            }
                            // `hurtServer`'s 0.4 push along the arrow, then Punch's shove (`doKnockback`).
                            let motion = self.vel / crate::knockback::TICK_RATE;
                            let direct = if self.spectral { "spectral arrow" } else { "arrow" };
                            mob.blow = Some(crate::session::events::Blow::new("arrow", direct));
                            // v1.8 Track 1: where the arrow hit, for the
                            // death's direct entity.
                            mob.striker = Some(crate::entity::loot_context::Striker {
                                attacker: self.owner.map(crate::entity::trident::Owner::Player),
                                direct: Some(crate::entity::loot_context::Direct::Projectile(
                                    direct,
                                    Some(self.hit_shot()),
                                )),
                                damage: "arrow",
                                weapon: None,
                            });
                            let killed = mob.damage_projectile_from(
                                damage,
                                &[crate::knockback::Push::projectile(motion)],
                                rng,
                                cause,
                            );
                            if !killed {
                                self.effects_on_mob(mob, rng);
                            }
                            let killed = !mob.alive();
                            self.report_kill(mob, killed, pierce > 0);
                            mob.shove_punch(u32::from(self.arrows_level(Enchantment::Punch)), motion);
                            events.push(EntityEvent::MobShot {
                                kind: mob.kind,
                                pos: mob.pos,
                                killed,
                                burning: mob.burning,
                                player_kill: self.from_player,
                                owner: self.owner,
                            });
                            if pierce == 0 {
                                return false;
                            }
                        }
                    }
                }
            }
            if let Some(t) = block {
                // Stuck just inside the block it hit.
                self.pos = from + step * t + step.normalize_or_zero() * 0.01;
                self.stuck = true;
                self.shake = SHAKE_TICKS;
                let cell = self.pos.floor().as_ivec3();
                let hit = from + step * t;
                let local = hit - cell.as_dvec3();
                let axis = (0..3)
                    .min_by(|&a, &b| {
                        local[a]
                            .abs()
                            .min((1.0 - local[a]).abs())
                            .total_cmp(&local[b].abs().min((1.0 - local[b]).abs()))
                    })
                    .unwrap();
                let mut normal = glam::IVec3::ZERO;
                normal[axis] = if local[axis] < 0.5 { -1 } else { 1 };
                // `AbstractCandleBlock.onProjectileHit`: a burning arrow
                // lights a candle; (v1.0 gap Track 8b) `CampfireBlock`'s and
                // `TntBlock`'s light a campfire and prime TNT.
                let burning = self.burning();
                if world.block(cell).is_some_and(|b| {
                    matches!(
                        crate::world::redstone_blocks::component(b),
                        Some(crate::world::redstone_blocks::Component::Target(_))
                    ) || matches!(
                        b.base(),
                        crate::world::block::Block::REDSTONE_ORE | crate::world::block::Block::DEEPSLATE_REDSTONE_ORE
                    ) || burning && lights(b)
                        // v0.16 Track A: `ChorusFlowerBlock.onProjectileHit`.
                        || crate::world::end_blocks::flower_age(b).is_some()
                        // v1.0 R2: `DecoratedPotBlock.onProjectileHit`.
                        || crate::world::utilities::decorated_pot_of(b).is_some()
                }) {
                    events.push(EntityEvent::ProjectileBlockHit {
                        cell,
                        pos: hit,
                        normal,
                        arrow: true,
                        burning,
                        mob_owned: self.shooter.is_some(),
                        by: owner_of(self.owner, self.shooter),
                        impact: crate::datapack::game_tags::impact_projectile(
                            if self.spectral { "spectral_arrow" } else { "arrow" },
                            true,
                        ),
                    });
                }
                // v1.1 Track 3: `onHitBlock` plays `getHitGroundSoundEvent`,
                // then `setSoundEvent(ARROW_HIT)`: a crossbow's arrow that
                // falls out and lands again hits as any arrow.
                self.hit_sound(hit, events);
                self.crossbow = false;
                self.age = 0.0;
                return true;
            }
            if self.from_player && !self.pvp {
                continue;
            }
            // v1.0 gap Track 8d: creative players are hit too (only
            // spectators and the dead are passed through, `canHitEntity`),
            // and refuse it.
            if let Some(hit) = ctx.players.iter().find(|t| {
                (t.targetable || t.invulnerable && t.alive && !t.spectator)
                    && t.contains(self.pos)
                    && !(self.from_player && Some(t.id) == self.owner)
            }) {
                let (min, max) = hit.aabb();
                events.push(landed(hit_location(from, self.pos, min, max)).on_player(hit.id));
                let (damage, push) = if self.from_player || self.java_base.is_some() {
                    // Another player's bow: the same damage, criticals, Punch and Flame as on mobs.
                    use crate::enchant::Enchantment;
                    let damage = self.hit_damage(self.vel.length(), rng);
                    let punch = 1.0 + 3.0 * self.arrows_level(Enchantment::Punch) as f64;
                    (damage, DVec3::new(self.vel.x, 0.0, self.vel.z).normalize_or_zero() * 3.0 * punch + DVec3::Y * 3.0)
                } else {
                    (
                        self.mob_damage(self.vel.length()) as f32,
                        DVec3::new(self.vel.x, 0.0, self.vel.z).normalize_or_zero() * 3.0 + DVec3::Y * 3.0,
                    )
                };
                // `AbstractArrow.onHitEntity` on a hit `hurtServer` refuses
                // (creative, or the hurt cooldown): the fire it lit is put
                // back and it bounces off.
                // v1.5 Track 2: a teammate's arrow is refused the same way
                // unless the team allows friendly fire.
                let shooter = ctx.players.iter().find(|t| self.from_player && Some(t.id) == self.owner);
                if hit.refuses_hit(damage, !self.from_player) || !hit.teams_allow(shooter) {
                    self.pos = from;
                    return self.bounce(rng, events);
                }
                if self.burning() {
                    events.push(EntityEvent::Ignite { player: hit.id, secs: 5.0 });
                }
                // v1.1 Track 3: `onHitEntity`'s `playSound(soundEvent, ..)`.
                self.hit_sound(self.pos, events);
                let punch = u32::from(self.arrows_level(crate::enchant::Enchantment::Punch));
                events.push(EntityEvent::PlayerHit {
                    java: Some(crate::knockback::Hit::arrow(self.vel / crate::knockback::TICK_RATE, punch)),
                    player: hit.id,
                    damage,
                    knockback: push.as_vec3(),
                    // v1.0 gap Track 8f: a player's arrow names its owner.
                    cause: if self.from_player {
                        crate::simulation::damage::Cause::PLAYER_ARROW
                            .by(self.owner.map(crate::entity::trident::Owner::Player))
                    } else {
                        // v1.0 gap Track 8g: a mob's arrow names its shooter.
                        self.cause.by(self.shooter.map(crate::entity::trident::Owner::Mob))
                    },
                });
                // R18: an arrow without Piercing that hurts sticks in the
                // player (`getPierceLevel() <= 0`).
                if self.enchants.level(crate::enchant::Enchantment::Piercing) == 0 {
                    events.push(EntityEvent::ArrowStuck { player: hit.id });
                }
                // R16c: `onHitEntity` sends the shooting player
                // `PLAY_ARROW_HIT_SOUND`, `ARROW_HIT_PLAYER` at their own ears
                // (`PLAYERS`, 0.18, 0.45); only the host hears sounds here.
                if self.from_player && self.owner == Some(PlayerId::HOST) && hit.id != PlayerId::HOST {
                    let sound = super::MobSound::Event(crate::event_cues::Cue::ArrowHitPlayer);
                    events.push(EntityEvent::Sound { sound, pos: self.pos });
                }
                if self.is_filled() || self.spectral {
                    events.push(EntityEvent::ArrowEffectsStart { player: hit.id });
                    self.effects_on_player(hit.id, events);
                    events.push(EntityEvent::ArrowEffectsEnd);
                }
                if let Some(attacker) = self.shooter {
                    events.push(EntityEvent::OwnerHurt { player: hit.id, attacker });
                }
                return false;
            }
        }
        // v1.0 R15b (ENV-01a): the bubble columns it flew through
        // (`AbstractArrow.onAboveBubbleColumn` and `onInsideBubbleColumn`,
        // only while not in the ground).
        if let Some(dy) = bubble_columns(world, start, self.pos, ARROW_HALF, ARROW_HEIGHT, self.vel.y / 20.0, false) {
            self.vel.y = dy * 20.0;
        }
        // v1.2 Track 4 (PLY-02c): and honey's side.
        if let Some(slide) = honey(world, self.pos, ARROW_HALF, ARROW_HEIGHT, self.vel / 20.0) {
            self.vel = slide * 20.0;
        }
        self.age < MAX_FLIGHT && !crate::physics::below_world(world, self.pos)
    }

    /// `AbstractArrow.tick`'s `lerpRotation`s: a fifth of the way from the
    /// look toward the motion (yaw by the short way round), which a
    /// first tick takes outright.
    fn turn_toward_motion(&mut self) {
        if self.vel.length_squared() < 1e-12 {
            return;
        }
        let (yaw, pitch) = rotation_of(self.vel);
        let (y0, p0) = self.rot.unwrap_or((yaw, pitch));
        self.rot = Some((lerp_rotation(y0, yaw), lerp_rotation(p0, pitch)));
        self.point_along_rotation();
    }

    /// `ProjectileDeflection.REVERSE`'s turn: the yaw by 170 to 190°, the
    /// pitch kept (the motion is the caller's).
    fn turn_back(&mut self, rng: &mut Rng) {
        let (yaw, pitch) = self.rot.unwrap_or_else(|| rotation_of(self.dir.as_dvec3()));
        self.rot = Some((yaw + reverse_turn(rng), pitch));
        self.point_along_rotation();
        // `ProjectileDeflection` turns `yRotO` as well.
        self.previous_dir = Vec3::ZERO;
    }

    pub(super) fn set_rotation(&mut self, [yaw, pitch]: [f64; 2]) {
        self.rot = Some((yaw as f32, pitch as f32));
        self.point_along_rotation();
        self.previous_dir = Vec3::ZERO;
    }

    fn point_along_rotation(&mut self) {
        if let Some(rot) = self.rot {
            self.dir = pointing(rot);
        }
    }

    /// `AbstractArrow.onHitEntity` on a hit refused: `deflect(REVERSE, ..,
    /// 0.2)`, back at a tenth of its speed and turned about, and left all
    /// but still (under 1e-7 blocks² a tick) it drops as an item if it may
    /// be picked up, and goes. Returns whether it stays.
    fn bounce(&mut self, rng: &mut Rng, events: &mut Vec<EntityEvent>) -> bool {
        self.vel = -self.vel * 0.1;
        self.turn_back(rng);
        if (self.vel / crate::knockback::TICK_RATE).length_squared() < 1e-7 {
            if self.pickup {
                let pos = self.pos + DVec3::Y * 0.1;
                events.push(EntityEvent::DropEquipment { stack: self.pickup_stack(), pos });
            }
            return false;
        }
        true
    }

    /// `clearFire` (water, rain): Flame's fire goes too.
    fn douse(&mut self) {
        self.fire = 0;
        self.doused = true;
    }

    /// `Entity.applyEffectsFromBlocks` for the box moving `from` to `to`:
    /// fire and lava set it alight, water then puts it out, and so does rain.
    fn touch_blocks<W: super::MobWorld + ?Sized>(&mut self, world: &W, from: DVec3, to: DVec3) {
        let touched = touched_blocks(world, from, to, ARROW_HALF, ARROW_HEIGHT);
        if touched.apply(&mut self.fire) || in_rain(world, to, ARROW_HEIGHT) {
            self.douse();
        }
    }

    /// Current velocity in blocks per second.
    pub fn velocity(&self) -> DVec3 {
        self.vel
    }

    /// On fire (`isOnFire`): a Flame bow's until water or rain puts it
    /// out, or set alight since it was shot.
    /// v1.10 Track 7: the arrow as a hit's direct entity sees it.
    pub(crate) fn hit_shot(&self) -> crate::entity::loot_context::Shot {
        crate::entity::loot_context::Shot { pos: self.pos, velocity: self.vel, on_fire: self.burning() }
    }

    pub fn burning(&self) -> bool {
        self.fire > 0 || !self.doused && self.enchants.has(crate::enchant::Enchantment::Flame)
    }

    /// v1.0 gap Track 8d: a LAN client's copy burns as the host says.
    pub fn set_burning(&mut self, burning: bool) {
        self.fire = if burning { self.fire.max(1) } else { 0 };
    }

    /// A piercing arrow needs the mobs' ids to remember what it passed through.
    pub(super) fn piercing(&self) -> bool {
        self.enchants.has(crate::enchant::Enchantment::Piercing)
    }

    pub fn is_stuck(&self) -> bool {
        self.stuck
    }

    /// v1.14 Track 19: whether a player who touches it may take it
    /// (`AbstractArrow.playerTouch`): stuck, and still.
    pub(super) fn takeable(&self) -> bool {
        self.pickup && self.stuck && self.shake <= 0.0
    }

    /// A guest's or a template's copy of one stuck in a block, `shake`
    /// ticks from still.
    pub(crate) fn set_stuck(&mut self, shake: u8) {
        self.stuck = true;
        self.shake = f32::from(shake).min(SHAKE_TICKS);
    }

    /// v1.14 Track 19: which way it points, `alpha` of the way through the
    /// tick (`getYRot(partialTicks)`, `getXRot(partialTicks)`).
    pub(super) fn facing(&self, alpha: f32) -> Vec3 {
        if self.previous_dir == Vec3::ZERO { self.dir } else { self.previous_dir.lerp(self.dir, alpha) }
    }

    /// v1.14 Track 19: how much deeper it sits than Java has it. Java stops
    /// an arrow 0.05 short of the face it hit on every axis it moves along
    /// (`AbstractArrow.onHitBlock`); this game's stuck arrow is 0.01 past
    /// it, in the block that holds it.
    pub(super) fn sunk(&self) -> DVec3 {
        if !self.stuck {
            return DVec3::ZERO;
        }
        let dir = self.dir.as_dvec3();
        let short = |v: f64| if v.abs() < 1e-4 { 0.0 } else { v.signum() * 0.05 };
        dir * 0.01 + DVec3::new(short(dir.x), short(dir.y), short(dir.z))
    }
}

/// v1.0 gap Track 8b: a block a burning projectile's hit lights or
/// primes: a candle or candle cake, a campfire, TNT.
impl super::Entities {
    /// v1.0 gap Track 8c: a scripted scene's arrow or trident
    /// (`--projectile`), stuck in the top of the block at `cell` slanting
    /// down along +X, burning (Flame's 100 seconds) with `fire`. Stuck, an
    /// `AbstractArrow`'s fire doesn't burn down. Neither despawns.
    pub fn stick_scripted_projectile(&mut self, trident: bool, cell: glam::IVec3, fire: bool) {
        let dir = DVec3::new(1.0, -1.0, 0.0).normalize();
        let pos = cell.as_dvec3() + DVec3::new(0.5, 0.98, 0.5);
        let fire = if fire { 2000 } else { 0 };
        if trident {
            self.tridents.push(super::trident::Trident::stuck(pos, dir, fire));
            return;
        }
        let mut a = Arrow::shot(pos, dir, 0.0, false);
        (a.pos, a.previous_pos, a.vel, a.stuck, a.fire) = (pos, pos, DVec3::ZERO, true, fire);
        // Software captures take minutes: the minute in the ground an arrow
        // gets before it goes starts long after the screenshot.
        a.age = -1.0e6;
        a.rot = Some(rotation_of(dir));
        self.arrows.push(a);
    }
}

/// v1.0 gap Track 8c: `EnderMan.hurtServer` refuses every projectile
/// (`#is_projectile`) and teleports away, unless it is riding
/// (`isPassenger`), and its `projectileReceivesSideEffectsOnHit` is false,
/// so an arrow or trident flies on through it.
pub(super) fn dodges_projectiles(mob: &Mob) -> bool {
    mob.kind == super::MobKind::Enderman && mob.riding.is_none()
}

/// v1.0 gap Track 8c: whether `hurtServer` refuses `amount` from an
/// `AbstractArrow` (an arrow or a trident): `Shulker.hurtServer` shut,
/// `WitherBoss.hurtServer` charging or armored, and the rest of
/// [`Mob::refuses_hit`], read with the arrow's damage type.
pub(super) fn refuses_arrow(mob: &mut Mob, amount: f32, source: crate::simulation::damage::Cause) -> bool {
    if mob.shulker.as_ref().is_some_and(|s| s.closed()) {
        return true;
    }
    let cause = mob.hit_cause.replace(source);
    let refused = mob.refuses_hit(amount);
    mob.hit_cause = cause;
    refused
}

pub(super) fn arrow_cause(owner: Option<super::PlayerId>, ctx: &super::Ctx) -> crate::simulation::damage::Cause {
    use crate::simulation::damage::Cause;
    Cause { creative_player: creative_owner(owner, ctx), ..Cause::ARROW }
}

pub(super) fn creative_owner(owner: Option<super::PlayerId>, ctx: &super::Ctx) -> bool {
    owner.is_some_and(|id| ctx.players.iter().any(|p| p.id == id && p.invulnerable && !p.spectator))
}

pub(super) fn lights(b: crate::world::block::Block) -> bool {
    crate::world::colour_blocks::candle::can_light(b)
        || crate::world::utilities::campfire_of(b).is_some()
        || b == crate::world::block::Block::TNT
}

/// `EntityTypes.ARROW`'s box: 0.5 × 0.5.
const ARROW_HALF: f64 = 0.25;
const ARROW_HEIGHT: f64 = 0.5;
/// The same box as a [`crate::physics::Shape`] (tridents share it).
pub(super) const ARROW_SHAPE: crate::physics::Shape =
    crate::physics::Shape { half_width: ARROW_HALF, height: ARROW_HEIGHT };

/// `Projectile.lerpRotation`: from `from` a fifth of the way to `to`, the
/// short way round (`from` moved by whole turns first).
pub(super) fn lerp_rotation(mut from: f32, to: f32) -> f32 {
    while to - from < -180.0 {
        from -= 360.0;
    }
    while to - from >= 180.0 {
        from += 360.0;
    }
    from + 0.2 * (to - from)
}

/// An `AbstractArrow`'s `yRot` and `xRot` for motion `v`: Java degrees,
/// yaw `atan2(x, z)`, pitch up from level.
pub(super) fn rotation_of(v: DVec3) -> (f32, f32) {
    (v.x.atan2(v.z).to_degrees() as f32, v.y.atan2(v.x.hypot(v.z)).to_degrees() as f32)
}

pub(super) fn saved_rotation(v: &serde_json::Value) -> Option<(f32, f32)> {
    let r = v.as_array()?;
    let (y, x) = (r.first()?.as_f64()? as f32, r.get(1)?.as_f64()? as f32);
    (y.is_finite() && x.is_finite()).then_some((y, x))
}

/// The way an `AbstractArrow` with `(yRot, xRot)` points.
pub(super) fn pointing((yaw, pitch): (f32, f32)) -> Vec3 {
    let (yaw, pitch) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
    DVec3::new(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos()).as_vec3()
}

/// `ProjectileDeflection.REVERSE`'s turn of the yaw: 170 to 190°.
pub(super) fn reverse_turn(rng: &mut Rng) -> f32 {
    170.0 + rng.next_f32() * 20.0
}

/// v1.0 gap Track 8b: the fire-related blocks a projectile's box (`half`
/// each way across, `height` tall) touched moving `from` to `to`
/// (`checkInsideBlocks`, every cell is a full block to it: fire's, lava's
/// and water's `getEntityInsideCollisionShape`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Touched {
    pub fire: bool,
    pub soul_fire: bool,
    pub lava: bool,
    pub water: bool,
}

impl Touched {
    /// The `InsideBlockEffectType`s in Java's order on `fire` ticks:
    /// `FIRE_IGNITE` (`igniteForSeconds(8)`), `LAVA_IGNITE`
    /// (`igniteForSeconds(15)`), then `EXTINGUISH`. Returns whether water
    /// put it out.
    pub fn apply(self, fire: &mut u16) -> bool {
        if self.fire {
            *fire = (*fire).max(160);
        }
        if self.lava {
            *fire = (*fire).max(300);
        }
        if self.water {
            *fire = 0;
        }
        self.water
    }
}

/// v1.2 Track 4 (PLY-02c): `HoneyBlock.entityInside` from a projectile's
/// `applyEffectsFromBlocks` after its move: a box (`half` each way across,
/// `height` tall) with its feet at `pos`, beside a honey block and falling
/// faster than `isSlidingDown` allows, slides down it at `doSlideMovement`'s
/// speed. `motion` and the result are blocks a tick; `None` when no honey
/// slides it. Projectiles are never on the ground, and none of them plays
/// the slide's sound or particles (`doesEntityDoHoneyBlockSlideEffects`).
pub(super) fn honey<W: BlockSource + ?Sized>(
    world: &W,
    pos: DVec3,
    half: f64,
    height: f64,
    motion: DVec3,
) -> Option<DVec3> {
    crate::physics::honey_slide(world, pos, crate::physics::Shape { half_width: half, height }, false, motion)
}

/// v1.0 R15b (ENV-01a): the bubble columns a box (`half` each way across,
/// `height` tall) touches moving `from` to `to`, each cell once
/// (`applyEffectsFromBlocks`), acting on the vertical speed `dy` (blocks
/// per tick) through `BubbleColumnBlock.entityInside`: `Projectile`'s
/// uncapped `onAboveBubbleColumn` / `onInsideBubbleColumn` (-0.03 over
/// magma, +0.1 at an upward column's top, +0.06 under it), or with `capped`
/// `Entity`'s (an Ender pearl's), [`crate::world::bubble::push`]. `None`
/// outside columns. Returns too where the box was above a column's top,
/// for its splashes (`sendBubbleColumnParticles`).
pub(super) fn bubble_columns<W: BlockSource + ?Sized>(
    world: &W,
    from: DVec3,
    to: DVec3,
    half: f64,
    height: f64,
    mut dy: f64,
    capped: bool,
) -> Option<f64> {
    use crate::world::{block::Block, bubble};
    let mut seen: Vec<glam::IVec3> = Vec::new();
    let samples = ((to - from).length() / 0.25).ceil().clamp(1.0, 64.0) as u32;
    for i in 0..=samples {
        let at = from.lerp(to, f64::from(i) / f64::from(samples));
        let (min, max) = (at - DVec3::new(half, 0.0, half), at + DVec3::new(half, height, half));
        let (lo, hi) = (min.floor().as_ivec3(), (max - DVec3::splat(1e-7)).floor().as_ivec3());
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                for x in lo.x..=hi.x {
                    let p = glam::IVec3::new(x, y, z);
                    let Some(b) = world.block(p).filter(|&b| bubble::is_column(b)) else { continue };
                    if seen.contains(&p) {
                        continue;
                    }
                    seen.push(p);
                    let (down, surface) = (bubble::drags(b), world.block(p + glam::IVec3::Y) == Some(Block::AIR));
                    dy = if capped {
                        bubble::push(dy, down, surface)
                    } else {
                        dy + match (down, surface) {
                            (true, _) => -0.03,
                            (false, true) => 0.1,
                            (false, false) => 0.06,
                        }
                    };
                }
            }
        }
    }
    (!seen.is_empty()).then_some(dy)
}

/// The cells the box sweeps, sampled every quarter block along the move.
pub(super) fn touched_blocks<W: BlockSource + ?Sized>(
    world: &W,
    from: DVec3,
    to: DVec3,
    half: f64,
    height: f64,
) -> Touched {
    let mut out = Touched::default();
    let samples = ((to - from).length() / 0.25).ceil().max(1.0) as u32;
    for i in 0..=samples {
        let at = from.lerp(to, f64::from(i) / f64::from(samples));
        let (min, max) = (at - DVec3::new(half, 0.0, half), at + DVec3::new(half, height, half));
        let (lo, hi) = (min.floor().as_ivec3(), (max - DVec3::splat(1e-7)).floor().as_ivec3());
        for y in lo.y..=hi.y {
            for z in lo.z..=hi.z {
                for x in lo.x..=hi.x {
                    let Some(b) = world.block(glam::IVec3::new(x, y, z)) else { continue };
                    out.fire |= b.is_fire();
                    out.soul_fire |= b == crate::world::nether_biome_blocks::SOUL_FIRE;
                    out.lava |= b.is_lava();
                    out.water |= b.holds_water();
                }
            }
        }
    }
    out
}

/// `Entity.isInRain`: rain on its cell or the cell at the top of its box.
pub(super) fn in_rain<W: super::MobWorld + ?Sized>(world: &W, pos: DVec3, height: f64) -> bool {
    let cell = pos.floor().as_ivec3();
    world.rains_on(cell) || world.rains_on(glam::IVec3::new(cell.x, (pos.y + height).floor() as i32, cell.z))
}

/// v1.0 R2: a block an impact projectile breaks when `Projectile.mayBreak`
/// allows: a chorus flower or a decorated pot.
pub(crate) fn breaks_on_impact(b: crate::world::block::Block) -> bool {
    crate::world::end_blocks::flower_age(b).is_some() || crate::world::utilities::decorated_pot_of(b).is_some()
}

/// v1.0 gap Track 8d: `Projectile.onHitBlock`'s `onProjectileHit` for a
/// projectile other than an arrow or trident that entered the solid
/// `cell` from `from`: target blocks and redstone ore react, and a burning
/// one lights a candle or campfire or primes TNT.
/// v1.0 R2: `impact` marks an `#impact_projectiles` projectile.
/// `by` is its owner (v1.0 gap Track 8e).
pub(super) fn block_hit(
    cell: glam::IVec3,
    from: DVec3,
    burning: bool,
    mob_owned: bool,
    by: Option<super::trident::Owner>,
    impact: bool,
) -> EntityEvent {
    let d = from.floor().as_ivec3() - cell;
    let axis = (0..3).max_by_key(|&a| d[a].abs()).unwrap_or(1);
    let mut normal = glam::IVec3::ZERO;
    normal[axis] = d[axis].signum();
    EntityEvent::ProjectileBlockHit { cell, pos: from, normal, arrow: false, burning, mob_owned, by, impact }
}

/// Java 26.4.1 BlockGetter.clip with COLLIDER and no fluid. Walk the
/// crossed cells in order, including brief crossings at block corners.
/// Fireballs store their centre, rockets their feet. The collision
/// context always needs the feet, independently of where the ray starts.
/// The caller supplies its face test because the slab and Java entry
/// tests can pick different faces at a corner.
pub(super) fn clip_blocks<W: BlockSource + ?Sized>(
    world: &W,
    from: DVec3,
    delta: DVec3,
    feet_y: f64,
    entry: impl Fn(DVec3, DVec3, DVec3, DVec3) -> Option<(f64, IVec3)>,
) -> Option<(f64, IVec3, IVec3)> {
    use crate::physics::JAVA_EPSILON;
    if delta.length_squared() < JAVA_EPSILON {
        return None;
    }
    // BlockGetter.traverseBlocks extends both ends for the cell walk
    // only. The shape test still uses the original segment.
    let start = from - delta * JAVA_EPSILON;
    let walk = (from + delta) + delta * JAVA_EPSILON - start;
    let mut cell = start.floor().as_ivec3();
    let step = walk.signum().as_ivec3();
    let interval = walk.abs().recip();
    let mut next = DVec3::from_array(std::array::from_fn(|i| {
        if walk[i] == 0.0 {
            return f64::INFINITY;
        }
        let fraction = start[i] - f64::from(cell[i]);
        interval[i] * if walk[i] > 0.0 { 1.0 - fraction } else { fraction }
    }));
    let context = crate::physics::CollisionContext::entity(feet_y, 0.0, false);
    let probe = from + delta * 0.001;
    for _ in 0..(walk.abs().ceil().element_sum() + 4.0) as usize {
        let mut hit: Option<(f64, IVec3)> = None;
        let mut inside = false;
        if world.block(cell).is_some_and(|b| b != crate::world::block::Block::AIR) {
            crate::physics::cell_boxes_context(world, cell, Some(context), |min, max| {
                if !max.cmpgt(min).all() {
                    return;
                }
                // VoxelShape.clip checks the probe against the entire
                // shape before it tries any individual entry face.
                inside |= probe.cmpge(min).all() && probe.cmplt(max).all();
                if !inside
                    && let Some((t, normal)) = entry(from, delta, min, max)
                    && t > 0.0
                    && t < hit.map_or(1.0, |(best, _)| best)
                {
                    hit = Some((t, normal));
                }
            });
        }
        if inside {
            return Some((0.001, cell, crate::physics::inside_hit_face(delta)));
        }
        if let Some((t, normal)) = hit {
            return Some((t, cell, normal));
        }
        let axis = if next.x < next.y && next.x < next.z {
            0
        } else if next.y < next.z {
            1
        } else {
            2
        };
        if next[axis] > 1.0 {
            break;
        }
        cell[axis] += step[axis];
        next[axis] += interval[axis];
    }
    None
}

/// v1.1 Track 6 (AUT-01b): where a projectile's move from `from` to `to`
/// met the box `min`..`max`: `AABB.clip`'s entry point, which Java's
/// `EntityHitResult` carries and `Projectile.onHit` posts
/// `projectile_land` at. A move that starts inside the box (the game's
/// point tests catch it there) or never meets it lands at `to`.
pub(super) fn hit_location(from: DVec3, to: DVec3, min: DVec3, max: DVec3) -> DVec3 {
    let d = to - from;
    match crate::physics::ray_aabb(from, d, min, max) {
        Some(t) if t > 0.0 && t <= 1.0 => from + d * t,
        _ => to,
    }
}

/// v1.9 Track 6: Java 26.4's `AbstractHurtingProjectile.killIfTooHigh`:
/// a fireball, wither skull, wind charge or dragon fireball whose block y is
/// over the dimension's top block plus 30 is killed (`killFromHeight`).
pub(super) fn too_high(pos: DVec3, dimension: crate::world::terrain::Dimension) -> bool {
    // `getBlockY() > getMaxY() + 30`; `max_y` is one past the top block.
    pos.y.floor() as i64 > i64::from(dimension.max_y()) - 1 + 30
}

/// v1.1 Track 6 (AUT-01b): the marker an entity hit at `pos` leaves for
/// the entity pass's `projectile_land`.
pub(super) fn landed(pos: DVec3) -> EntityEvent {
    EntityEvent::ProjectileLanded { pos, on: None }
}

/// v1.0 gap Track 8e: a projectile's owner from its player owner and the
/// mob that shot it, the mob first.
pub(super) fn owner_of(player: Option<PlayerId>, mob: Option<u32>) -> Option<Owner> {
    mob.map(Owner::Mob).or(player.map(Owner::Player))
}

/// Only index the passengers while at least one shot still needs its
/// owner. A dismount takes effect on the next pass.
#[derive(Default)]
pub(super) struct ProjectileVehicles {
    carts: Vec<(u32, DVec3, DVec3)>,
    roots: VehicleRoots,
}

impl ProjectileVehicles {
    pub(super) fn new(mobs: &[Mob], carts: &[Minecart], check_owners: bool) -> Self {
        let roots = if check_owners { VehicleRoots::new(mobs, carts) } else { VehicleRoots::default() };
        let carts = carts
            .iter()
            .map(|cart| {
                let (min, max) = cart.aabb();
                (cart.id, min, max)
            })
            .collect();
        Self { carts, roots }
    }

    pub(super) fn group(&self, owner: Option<Owner>, players: &[Target]) -> OwnerGroup<'_> {
        // A saved seat alone doesn't resolve an absent player.
        let owner = owner.filter(|o| match *o {
            Owner::Player(id) => players.iter().any(|p| p.id == id),
            Owner::Mob(uid) => uid != 0,
        });
        let root = owner.and_then(|o| self.roots.of(o));
        OwnerGroup { owner, root, vehicles: self }
    }
}

pub(super) struct OwnerGroup<'a> {
    owner: Option<Owner>,
    root: Option<u32>,
    vehicles: &'a ProjectileVehicles,
}

impl OwnerGroup<'_> {
    /// Projectile.canHitEntity excludes the entire entity graph until
    /// LeftOwner, even when the shot is already clear of the shooter.
    pub(super) fn contains(&self, target: Owner) -> bool {
        self.owner == Some(target) || self.root.is_some_and(|root| self.vehicles.roots.of(target) == Some(root))
    }

    pub(super) fn hittable_carts(&self) -> impl Iterator<Item = (u32, DVec3, DVec3)> + '_ {
        self.vehicles.carts.iter().copied().filter(|(id, ..)| self.root != Some(*id))
    }

    /// Projectile.checkLeftOwner tests the swept box inflated by one
    /// block against *each* box, independent of whether it can be hit.
    /// A rocket can hit its group in this same tick once clear.
    pub(super) fn check_left_owner(
        &mut self,
        (min, max): (DVec3, DVec3),
        movement: DVec3,
        mobs: &[Mob],
        players: &[Target],
    ) -> bool {
        if self.owner.is_none() {
            return true;
        }
        let min = min + movement.min(DVec3::ZERO) - DVec3::ONE;
        let max = max + movement.max(DVec3::ZERO) + DVec3::ONE;
        let overlaps = |(lo, hi): (DVec3, DVec3)| min.cmplt(hi).all() && max.cmpgt(lo).all();
        if players.iter().any(|p| self.contains(Owner::Player(p.id)) && overlaps(p.aabb()))
            || mobs.iter().any(|m| self.contains(Owner::Mob(m.uid)) && overlaps(m.aabb()))
            || self.vehicles.carts.iter().any(|&(id, lo, hi)| self.root == Some(id) && overlaps((lo, hi)))
        {
            return false;
        }
        self.owner = None;
        self.root = None;
        true
    }
}

/// v1.0 gap Track 8d: a projectile's `remainingFireTicks` over a tick's
/// move from `from` to `to` with a box `half` wide either way and `height`
/// tall: `applyEffectsFromBlocks` (fire 8 seconds, lava 15, water and rain
/// put it out), then `Entity.baseTick` burns it down a tick.
pub(super) fn tick_fire<W: super::MobWorld + ?Sized>(
    fire: &mut u16,
    world: &W,
    from: DVec3,
    to: DVec3,
    half: f64,
    height: f64,
) {
    if touched_blocks(world, from, to, half, height).apply(fire) || in_rain(world, to, height) {
        *fire = 0;
    }
    *fire = fire.saturating_sub(1);
}

/// `Entity.isInWaterOrRain` at the start of a tick: its box touches
/// water, or rain falls on it.
pub(super) fn in_water_or_rain<W: super::MobWorld + ?Sized>(world: &W, pos: DVec3, half: f64, height: f64) -> bool {
    touched_blocks(world, pos, pos, half, height).water || in_rain(world, pos, height)
}

/// How far along `step` (0..=1) from `from` it first enters a solid cell.
fn first_solid<W: BlockSource + ?Sized>(world: &W, from: DVec3, step: DVec3) -> Option<f64> {
    let to = from + step;
    let (lo, hi) = (from.min(to).floor().as_ivec3(), from.max(to).floor().as_ivec3());
    let mut first: Option<f64> = None;
    for y in lo.y..=hi.y {
        for z in lo.z..=hi.z {
            for x in lo.x..=hi.x {
                let cell = glam::IVec3::new(x, y, z);
                let Some(block) = world.block(cell).filter(|b| b.stops_flight()) else { continue };
                // Candles, candle cakes and straw beds hit by their Java
                // collision shape (`getShape`), not their drawn boxes.
                let boxes = if let Some(boxes) = crate::world::colour_blocks::collision(block) {
                    boxes
                } else if block.shaped().is_some() {
                    crate::world::shape::shape(
                        block,
                        |f| world.block(cell + f.offset()).unwrap_or(crate::world::block::Block::AIR),
                        world.block(cell - glam::IVec3::Y).unwrap_or(crate::world::block::Block::AIR),
                    )
                } else {
                    crate::world::shape::Boxes::from_box(crate::world::shape::Box16::FULL)
                };
                for bx in boxes.as_slice() {
                    let min = cell.as_dvec3() + DVec3::from_array(bx.min.map(|v| v as f64 / 16.0));
                    let max = cell.as_dvec3() + DVec3::from_array(bx.max.map(|v| v as f64 / 16.0));
                    if let Some(t) = crate::physics::ray_aabb(from, step, min, max).filter(|&t| t <= 1.0) {
                        first = Some(first.map_or(t, |f: f64| f.min(t)));
                    }
                }
            }
        }
    }
    first
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Ctx, MobKind, PlayerId, Target, mounts::MOB_VEHICLE};
    use crate::physics::test_util::Grid;
    use crate::world::block::Block;
    use crate::world::terrain::Dimension;
    use glam::IVec3;

    #[test]
    fn owner_groups_only_connect_through_loaded_vehicles() {
        use crate::entity::minecart::CartKind;
        let mut cart = Minecart::new(1, CartKind::Rideable, DVec3::ZERO);
        let rider = PlayerId(1);
        cart.rider = Some(rider);
        let mut mobs: Vec<_> = (1..=5)
            .map(|uid| {
                let mut m = Mob::new(MobKind::Cow, DVec3::ZERO, 0.0);
                m.uid = uid;
                m
            })
            .collect();
        mobs[1].riding = Some(MOB_VEHICLE | 1);
        mobs[2].riding = Some(MOB_VEHICLE | 2);
        // Neither missing parents nor a cycle in an old save can
        // connect unrelated shots to a vehicle or another passenger.
        for (a, b) in [(9, 9), (5, 4)] {
            mobs[3].riding = Some(MOB_VEHICLE | a);
            mobs[4].riding = Some(MOB_VEHICLE | b);
            let vehicles = ProjectileVehicles::new(&mobs, std::slice::from_ref(&cart), true);
            let root = vehicles.group(Some(Owner::Mob(1)), &[]);
            assert!(root.contains(Owner::Mob(3)));
            assert!(!root.contains(Owner::Player(rider)));
            assert_eq!(root.hittable_carts().count(), 1);
            assert!(!vehicles.group(Some(Owner::Mob(4)), &[]).contains(Owner::Mob(5)));
            // The player logged out, but their seat is still saved.
            let missing = vehicles.group(Some(Owner::Player(rider)), &[]);
            assert_eq!(missing.hittable_carts().count(), 1);
        }
    }

    /// Java 26.4.1 AbstractArrow.startFalling resets life, even for an
    /// arrow saved in the block for longer than our flight limit.
    #[test]
    fn an_old_arrow_falls_and_sticks_again_when_its_block_breaks() {
        let mut world = Grid::flat(10);
        let block = IVec3::new(0, 12, 0);
        world.set(block, Block::STONE);
        let ctx = Ctx::overworld(vec![], 1.0);
        let mut rng = Rng::new(1);
        let mut tick = |a: &mut Arrow, world: &Grid| {
            a.update(
                &mut ProjectileTick::at(world, &ctx, &mut [], &Default::default(), &mut rng, &mut Vec::new()),
                &[],
                None,
            )
        };
        let mut arrow = Arrow::shot(DVec3::new(0.5, 15.0, 0.5), DVec3::NEG_Y, 1.0, true);
        for _ in 0..241 {
            assert!(tick(&mut arrow, &world));
        }
        assert!(arrow.takeable() && arrow.age > MAX_FLIGHT);
        assert_eq!(arrow.pos.floor().as_ivec3(), block);
        let mut arrow = Arrow::load(&arrow.save()).unwrap();
        world.set(block, Block::AIR);
        assert!(tick(&mut arrow, &world));
        assert!(!arrow.is_stuck());
        let released = arrow.pos;
        assert!(tick(&mut arrow, &world), "time in the block must not expire its flight");
        assert!(arrow.pos.y < released.y);
        for _ in 0..20 {
            assert!(tick(&mut arrow, &world));
        }
        assert!(arrow.takeable());
        assert_eq!(arrow.pos.floor().as_ivec3(), IVec3::new(0, 9, 0));
    }

    /// Java 26.4.1 AbstractArrow.onHitEntity rolls an integer bonus after
    /// rounding the damage up. A six-damage hit can reach ten.
    #[test]
    fn critical_arrow_damage_includes_the_full_bonus() {
        let mut arrow = Arrow::shot(DVec3::ZERO, DVec3::X, 1.0, true);
        let mut rng = Rng::new(5);
        for (base, speed, expected) in [(None, BOW_SPEED, 6..=10), (Some(4.5), 20.0, 5..=8), (Some(0.0), 20.0, 0..=1)] {
            arrow.java_base = base;
            let mut rolls: Vec<_> = (0..128).map(|_| arrow.hit_damage(speed, &mut rng) as u32).collect();
            rolls.sort_unstable();
            rolls.dedup();
            assert_eq!(rolls, expected.collect::<Vec<_>>());
        }
        arrow.java_base = Some(f64::MAX);
        assert_eq!(arrow.hit_damage(20.0, &mut rng), i32::MAX as f32);
        arrow.critical = false;
        arrow.java_base = None;
        assert_eq!(arrow.hit_damage(BOW_SPEED, &mut rng), 6.0);
    }

    /// v1.0 R15b (ENV-01a): `Projectile`'s bubble column handlers add to
    /// the vertical speed for every column cell the move touches, once each
    /// and uncapped: +0.06 inside an upward column, +0.1 at its top, -0.03
    /// over magma; `Entity`'s (an Ender pearl's) cap as `bubble::push`.
    #[test]
    fn projectiles_meet_bubble_columns_once_a_cell() {
        use crate::world::bubble::{DOWN, UP};
        let mut g = Grid::flat(0);
        for y in 0..5 {
            g.set(IVec3::new(0, y, 0), UP);
            g.set(IVec3::new(2, y, 0), DOWN);
        }
        let inside = DVec3::new(0.5, 1.2, 0.5);
        // One cell inside, once however long the box lingers in it.
        assert_eq!(bubble_columns(&g, inside, inside + DVec3::Y * 0.3, 0.125, 0.25, 0.0, false), Some(0.06));
        // Rising through two cells and into the top one: 0.06 + 0.06 + 0.1.
        let up = bubble_columns(&g, DVec3::new(0.5, 2.2, 0.5), DVec3::new(0.5, 4.2, 0.5), 0.125, 0.25, 0.0, false);
        assert!((up.unwrap() - 0.22).abs() < 1e-9, "{up:?}");
        // Uncapped, where an `Entity` stops at 0.7 inside a column.
        let uncapped = bubble_columns(&g, inside, inside, 0.125, 0.25, 0.68, false).unwrap();
        assert!((uncapped - 0.74).abs() < 1e-9, "{uncapped}");
        assert_eq!(bubble_columns(&g, inside, inside, 0.125, 0.25, 0.68, true), Some(0.7));
        // Over magma.
        let down = DVec3::new(2.5, 1.2, 0.5);
        assert_eq!(bubble_columns(&g, down, down, 0.125, 0.25, 0.0, false), Some(-0.03));
        // Outside a column nothing happens.
        let out = DVec3::new(5.5, 1.2, 0.5);
        assert_eq!(bubble_columns(&g, out, out, 0.125, 0.25, 0.0, false), None);
    }

    #[test]
    fn mob_arrows_hit_other_mobs_skip_the_shooter_and_keep_mob_credit() {
        let world = Grid::flat(0);
        let ctx = Ctx { dimension: Dimension::Nether, ..Ctx::overworld(vec![], 1.) };
        let mut e = crate::entity::Entities::new(3);
        e.spawn(MobKind::Piglin, DVec3::new(0.5, 1., 0.5));
        e.spawn(MobKind::Cow, DVec3::new(5.5, 1., 0.5));
        e.ensure_mob_ids();
        let (shooter, victim) = (e.mobs[0].uid, e.mobs[1].uid);
        let before = e.mobs[0].health;
        let mut arrow =
            Arrow::aimed(e.mobs[0].pos + DVec3::Y, e.mobs[1].pos + DVec3::Y, "was shot by a piglin", &mut e.rng);
        arrow.shooter = Some(shooter);
        let mut events = Vec::new();
        for _ in 0..20 {
            if !arrow.update(
                &mut ProjectileTick::at(&world, &ctx, &mut e.mobs, &Default::default(), &mut e.rng, &mut events),
                &[],
                None,
            ) {
                break;
            }
        }
        assert!(events.iter().any(
            |ev| matches!(ev, EntityEvent::MobHit { target, attacker, .. } if *target == victim && *attacker == shooter)
        ));
        e.resolve_mob_hits(&mut events);
        assert_eq!(e.mobs[0].health, before);
        assert!(e.mobs[1].health < MobKind::Cow.max_health());
        assert!(e.orbs.is_empty(), "mob shots award no player kill XP");
    }

    /// v1.1 Track 6 (AUT-01b): `Projectile.onHit` posts `projectile_land`
    /// for an entity hit at `EntityHitResult.getLocation`, where the
    /// arrow's move met the box, not where the arrow stopped; a piercing
    /// arrow's every hit is an `onHit` of its own (`hitTargetsOrDeflectSelf`).
    #[test]
    fn entity_hits_land_where_the_move_met_each_box() {
        let world = Grid::flat(0);
        let ctx = Ctx::overworld(vec![], 1.);
        let landings = |pierce: u8| {
            let mut mobs = [
                Mob::new(MobKind::Cow, DVec3::new(5.5, 1.0, 0.5), 0.0),
                Mob::new(MobKind::Cow, DVec3::new(8.5, 1.0, 0.5), 0.0),
            ];
            (mobs[0].uid, mobs[1].uid) = (1, 2);
            let faces: Vec<f64> = mobs.iter().map(|m| m.aabb().0.x).collect();
            let mut arrow = Arrow::shot(DVec3::new(0.5, 1.9, 0.5), DVec3::X, 1.0, true);
            arrow.vel = DVec3::new(60.0, 0.0, 0.0);
            arrow.enchants = crate::enchant::Enchants::NONE.with(crate::enchant::Enchantment::Piercing, pierce);
            let mut events = Vec::new();
            let mut rng = Rng::new(4);
            for _ in 0..10 {
                if !arrow.update(
                    &mut ProjectileTick::at(&world, &ctx, &mut mobs, &Default::default(), &mut rng, &mut events),
                    &[],
                    None,
                ) {
                    break;
                }
            }
            let landed: Vec<DVec3> = events
                .iter()
                .filter_map(|e| match *e {
                    EntityEvent::ProjectileLanded { pos, .. } => Some(pos),
                    _ => None,
                })
                .collect();
            (landed, faces)
        };
        let (landed, faces) = landings(0);
        assert_eq!(landed.len(), 1, "{landed:?}");
        assert!((landed[0].x - faces[0]).abs() < 1e-9, "on the near face, not inside: {landed:?} {faces:?}");
        let (landed, faces) = landings(1);
        assert_eq!(landed.len(), 2, "a piercing arrow lands on each: {landed:?}");
        for (at, face) in landed.iter().zip(&faces) {
            assert!((at.x - face).abs() < 1e-9, "{landed:?} {faces:?}");
        }
    }

    /// v1.1 Track 6 (AUT-01b): the entity pass posts each landing marker a
    /// projectile's update left as `projectile_land`, naming no block, and
    /// leaves every other event.
    #[test]
    fn landing_markers_become_projectile_land_events() {
        use crate::world::vibration::GameEvent;
        let mut e = crate::entity::Entities::new(3);
        let (a, b) = (DVec3::new(1.0, 2.0, 3.0), DVec3::new(4.0, 5.0, 6.0));
        let mut events = vec![
            landed(DVec3::ZERO),
            landed(a),
            EntityEvent::IgniteBlock { cell: IVec3::ZERO, mob_owned: false },
            landed(b),
        ];
        let source = crate::entity::sculk_events::Sculk::projectile_source(Some(PlayerId::HOST), None);
        assert_eq!(e.sculk.land_on_entities(&mut events, 1, source), 2);
        assert_eq!(events.len(), 2, "earlier events and the others stay: {events:?}");
        let posted: Vec<(DVec3, GameEvent)> = e.sculk.events.iter().map(|p| (p.0, p.1)).collect();
        assert_eq!(posted, vec![(a, GameEvent::ProjectileLand), (b, GameEvent::ProjectileLand)]);
        assert!(e.sculk.events.iter().all(|p| p.3.is_none()), "no block is named");
    }

    /// v1.14 Track 1: a bed of petals has no collision shape, which is what
    /// `ProjectileUtil`'s `ClipContext.Block.COLLIDER` meets.
    #[test]
    fn an_arrow_flies_through_a_flower_bed() {
        use crate::world::{biome_plants, block::Facing, overworld_blocks::PINK_PETALS, petals};
        let mut world = Grid::flat(0);
        let (from, step) = (DVec3::new(0.5, 0.03, 0.5), DVec3::X * 4.0);
        for family in [PINK_PETALS, biome_plants::WILDFLOWERS, biome_plants::LEAF_LITTER] {
            for facing in Facing::ALL {
                world.set(IVec3::new(2, 0, 0), petals::block(family, facing, 4));
                assert_eq!(first_solid(&world, from, step), None, "{}", family.name());
            }
        }
        world.set(IVec3::new(2, 0, 0), Block::STONE);
        assert!(first_solid(&world, from, step).is_some());
    }

    #[test]
    fn a_clipped_block_corner_stops_the_arrow_before_a_mob_behind_it() {
        let mut world = Grid::flat(10);
        world.set(IVec3::new(0, 20, 0), Block::STONE);
        // One step from the air beside the block, across its corner, into
        // the air past it, with a cow standing just beyond.
        let (from, to) = (DVec3::new(-0.04, 20.5, 0.92), DVec3::new(0.06, 20.5, 1.02));
        assert!(world.block((to).floor().as_ivec3()).is_some_and(|b| !b.is_solid()));
        let t = first_solid(&world, from, to - from).expect("the corner is crossed");
        assert!((0.3..0.5).contains(&t), "{t}");

        let mut mobs = [Mob::new(MobKind::Cow, DVec3::new(0.06, 20.0, 1.46), 0.0)];
        let dt = 1.0 / 60.0;
        let mut arrow = Arrow::shot(from, (to - from).normalize(), 1.0, true);
        arrow.pos = from;
        arrow.vel = (to - from) / dt + DVec3::Y * GRAVITY * dt;
        let ctx = Ctx::overworld(vec![Target::new(PlayerId::HOST, DVec3::new(50.0, 10.0, 0.0), true)], 1.0);
        let mut events = Vec::new();
        assert!(arrow.update(
            &mut ProjectileTick {
                dt,
                ..ProjectileTick::at(&world, &ctx, &mut mobs, &Default::default(), &mut Rng::new(1), &mut events)
            },
            &[],
            None
        ));
        assert!(arrow.is_stuck());
        assert_eq!(arrow.pos.floor().as_ivec3(), IVec3::new(0, 20, 0));
        // Only the block hit's sound (v1.1 Track 3).
        assert!(events.iter().all(|e| matches!(e, EntityEvent::Sound { .. })), "{events:?}");
        assert_eq!(mobs[0].health, MobKind::Cow.max_health());
    }
    #[test]
    fn only_a_flame_arrow_lights_the_candle_it_hits() {
        use crate::world::colour_blocks::candle;
        let ctx = Ctx::overworld(vec![Target::new(PlayerId::HOST, DVec3::new(50.0, 10.0, 0.0), true)], 1.0);
        // Two candles leave a gap at the block's centre between their bodies,
        // but Java's collision box for them covers it.
        for (flame, count) in [(false, 1), (true, 1), (true, 2)] {
            let mut world = Grid::flat(10);
            world.set(IVec3::new(0, 11, 0), candle::candle(3, count, false, false));
            let mut arrow = Arrow::shot(DVec3::new(0.5, 14.0, 0.5), DVec3::NEG_Y, 1.0, true);
            if flame {
                arrow.enchants.set(crate::enchant::Enchantment::Flame, 1);
            }
            let mut events = Vec::new();
            for _ in 0..40 {
                if !arrow.update(
                    &mut ProjectileTick::at(&world, &ctx, &mut [], &Default::default(), &mut Rng::new(1), &mut events),
                    &[],
                    None,
                ) || arrow.is_stuck()
                {
                    break;
                }
            }
            assert!(arrow.is_stuck());
            assert_eq!(arrow.pos.floor().as_ivec3(), IVec3::new(0, 11, 0), "stuck in the candle");
            let lit = events.iter().any(|e| {
                matches!(e, EntityEvent::ProjectileBlockHit { cell, burning: true, .. } if *cell == IVec3::new(0, 11, 0))
            });
            assert_eq!(lit, flame, "{events:?}");
        }
    }

    #[test]
    fn dispenser_arrows_hurt_mobs_and_players_without_player_kill_credit() {
        let world = Grid::flat(10);
        for player in [false, true] {
            let mut arrow = Arrow::dispensed(DVec3::new(0.5, 11.0, 0.5), DVec3::X * 22.0);
            assert!((arrow.vel.length() - 22.0).abs() < 0.001);
            let mut mobs =
                if player { Vec::new() } else { vec![Mob::new(MobKind::Cow, DVec3::new(2.0, 10.0, 0.5), 0.0)] };
            let ctx = Ctx::overworld(
                vec![Target::new(PlayerId::HOST, DVec3::new(if player { 2.0 } else { 50.0 }, 10.0, 0.5), true)],
                1.0,
            );
            let mut events = Vec::new();
            let mut rng = Rng::new(7);
            for _ in 0..20 {
                if !arrow.update(
                    &mut ProjectileTick::at(&world, &ctx, &mut mobs, &Default::default(), &mut rng, &mut events),
                    &[],
                    None,
                ) {
                    break;
                }
            }
            if player {
                assert!(events.iter().any(|e| matches!(
                    e,
                    EntityEvent::PlayerHit { cause: crate::simulation::damage::Cause::ARROW, .. }
                )));
            } else {
                assert!(events.iter().any(|e| matches!(e, EntityEvent::MobShot { player_kill: false, .. })));
                assert!(mobs[0].health < MobKind::Cow.max_health());
            }
        }
    }
    /// v1.0 gap Track 8d: a creative player (`abilities.invulnerable`) and
    /// a player whose hurt cooldown refuses the hit are still hit, and the
    /// arrow bounces back off them (`deflect(REVERSE)`) with no damage.
    #[test]
    fn arrows_bounce_off_players_who_refuse_them() {
        let world = Grid::flat(10);
        let at = DVec3::new(2.0, 10.0, 0.5);
        for (invulnerable, last_hurt) in [(true, None), (false, Some(10.0)), (false, None)] {
            let mut arrow = Arrow::dispensed(DVec3::new(0.5, 11.0, 0.5), DVec3::X * 22.0);
            let player = Target { invulnerable, last_hurt, ..Target::new(PlayerId::HOST, at, !invulnerable) };
            let ctx = Ctx::overworld(vec![player], 1.0);
            let (mut events, mut rng) = (Vec::new(), Rng::new(7));
            let mut bounced = false;
            for _ in 0..3 {
                if !arrow.update(
                    &mut ProjectileTick::at(&world, &ctx, &mut Vec::new(), &Default::default(), &mut rng, &mut events),
                    &[],
                    None,
                ) {
                    break;
                }
                bounced |= arrow.vel.x < 0.0;
            }
            let hit = events.iter().any(|e| matches!(e, EntityEvent::PlayerHit { .. }));
            let refused = invulnerable || last_hurt.is_some();
            assert_eq!((hit, bounced), (!refused, refused), "invulnerable {invulnerable}, cooling {last_hurt:?}");
        }
    }

    /// v0.15 integration review: a raider killed only by a player's arrow
    /// still names that player, so a ranged raid win crowns the hero.
    #[test]
    fn a_player_arrow_marks_the_raider_it_hits_with_its_owner() {
        let world = Grid::flat(10);
        let mut arrow = Arrow::shot(DVec3::new(0.5, 11.5, 0.5), DVec3::X, 1.0, true);
        arrow.owner = Some(PlayerId::HOST);
        let mut mobs = vec![Mob::new(MobKind::Pillager, DVec3::new(3.0, 10.0, 0.5), 0.0)];
        let ctx = Ctx::overworld(vec![Target::new(PlayerId::HOST, DVec3::new(-50.0, 10.0, 0.5), true)], 1.0);
        let mut events = Vec::new();
        let mut rng = Rng::new(7);
        for _ in 0..20 {
            if !arrow.update(
                &mut ProjectileTick::at(&world, &ctx, &mut mobs, &Default::default(), &mut rng, &mut events),
                &[],
                None,
            ) {
                break;
            }
        }
        assert!(mobs[0].health < MobKind::Pillager.max_health(), "the arrow hit");
        assert!(mobs[0].player_hit_left > 0.0);
        assert_eq!(mobs[0].illager.as_ref().unwrap().raider.last_player, Some(PlayerId::HOST));
    }

    /// v1.1 Track 3: `AbstractArrow.soundEvent`: a crossbow's arrow hits a
    /// block and a mob with `item.crossbow.hit`, a bow's with
    /// `entity.arrow.hit`, and the field survives a save and reload (older
    /// saves, with no `sound`, load as a bow's).
    #[test]
    fn a_crossbow_arrow_hits_with_the_crossbow_s_sound_and_keeps_it_through_a_save() {
        use crate::event_cues::Cue;
        let cues = |events: &[EntityEvent]| -> Vec<Cue> {
            events
                .iter()
                .filter_map(|e| match e {
                    EntityEvent::Sound { sound: super::super::MobSound::Event(c), .. } => Some(*c),
                    _ => None,
                })
                .collect()
        };
        for crossbow in [false, true] {
            let expected = if crossbow { Cue::CrossbowHit } else { Cue::ArrowHit };
            // Into the ground.
            let world = Grid::flat(10);
            let mut arrow = Arrow::shot(DVec3::new(0.5, 14.0, 0.5), DVec3::NEG_Y, 1.0, true);
            arrow.crossbow = crossbow;
            let mut events = Vec::new();
            for _ in 0..40 {
                if !arrow.update(
                    &mut ProjectileTick::at(
                        &world,
                        &sky_ctx(),
                        &mut [],
                        &Default::default(),
                        &mut Rng::new(1),
                        &mut events,
                    ),
                    &[],
                    None,
                ) || arrow.is_stuck()
                {
                    break;
                }
            }
            assert!(arrow.is_stuck());
            assert_eq!(cues(&events), vec![expected], "onHitBlock");
            assert!(!arrow.crossbow, "`onHitBlock` resets it to `ARROW_HIT`");
            // Into a mob.
            let mut mobs = [Mob::new(MobKind::Zombie, DVec3::new(3.0, 10.0, 0.5), 0.0)];
            let mut arrow = Arrow::shot(DVec3::new(0.5, 11.0, 0.5), DVec3::X, 1.0, true);
            arrow.crossbow = crossbow;
            let mut events = Vec::new();
            for _ in 0..20 {
                if !arrow.update(
                    &mut ProjectileTick::at(
                        &world,
                        &sky_ctx(),
                        &mut mobs,
                        &Default::default(),
                        &mut Rng::new(1),
                        &mut events,
                    ),
                    &[],
                    None,
                ) {
                    break;
                }
            }
            assert!(mobs[0].health < MobKind::Zombie.max_health(), "the arrow hit");
            assert_eq!(cues(&events), vec![expected], "onHitEntity");
            // Saved as Java's `SoundEvent`.
            let saved = arrow.save();
            assert_eq!(saved["sound"], expected.event());
            assert_eq!(Arrow::load(&saved).unwrap().crossbow, crossbow);
        }
        let mut old = Arrow::shot(DVec3::ZERO, DVec3::X, 1.0, true).save();
        old.as_object_mut().unwrap().remove("sound");
        assert!(!Arrow::load(&old).unwrap().crossbow, "a save from before v1.1 loads as a bow's arrow");
    }

    fn sky_ctx() -> Ctx {
        Ctx::overworld(vec![Target::new(PlayerId::HOST, DVec3::new(50.0, 10.0, 0.0), true)], 1.0)
    }

    /// A test world where rain falls everywhere.
    struct Rainy(Grid);

    impl BlockSource for Rainy {
        fn block(&self, p: IVec3) -> Option<Block> {
            self.0.block(p)
        }
    }

    impl crate::entity::MobWorld for Rainy {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, _: i32, _: i32) -> Option<i32> {
            Some(self.0.floor_y - 1)
        }
        fn exposed(&self, p: IVec3) -> bool {
            p.y >= self.0.floor_y
        }
        fn rains_on(&self, _: IVec3) -> bool {
            true
        }
    }

    /// v1.0 gap Track 8b: `AbstractArrow.tick`'s look eases a fifth of the
    /// way toward the motion each tick in flight, so a falling arrow's
    /// nose lags its path.
    #[test]
    fn an_arrows_look_eases_toward_its_motion() {
        let world = Grid::flat(0);
        let mut a = Arrow::shot(DVec3::new(0.5, 50.0, 0.5), DVec3::X, 1.0, true);
        let (mut rng, mut events) = (Rng::new(1), Vec::new());
        assert!(a.update(
            &mut ProjectileTick::at(&world, &sky_ctx(), &mut [], &Default::default(), &mut rng, &mut events),
            &[],
            None
        ));
        assert_eq!(a.rot, Some((90.0, 0.0)), "the first tick takes the launch motion");
        for _ in 0..5 {
            let (_, before) = a.rot.unwrap();
            let (_, want) = rotation_of(a.velocity());
            assert!(a.update(
                &mut ProjectileTick::at(&world, &sky_ctx(), &mut [], &Default::default(), &mut rng, &mut events),
                &[],
                None
            ));
            let (_, pitch) = a.rot.unwrap();
            assert!((pitch - (before + 0.2 * (want - before))).abs() < 1e-4, "{pitch} from {before} toward {want}");
        }
        let (_, path) = rotation_of(a.velocity());
        assert!(a.rot.unwrap().1 > path, "the nose lags the falling path");
        assert!((a.dir.as_dvec3() - pointing(a.rot.unwrap()).as_dvec3()).length() < 1e-6);
    }

    /// v1.0 gap Track 8b: an arrow refused by what it hits
    /// (`deflect(REVERSE, .., 0.2)`) goes back at a tenth of its speed with
    /// its yaw turned 170 to 190°, then eases round toward its new motion.
    #[test]
    fn a_bounced_arrow_turns_about_and_eases_round() {
        let world = Grid::flat(0);
        let mut mobs = vec![Mob::new(MobKind::Skeleton, DVec3::new(-5.0, 49.0, 0.5), 0.0)];
        mobs[0].uid = 9;
        let painting = ArrowTarget {
            struck: Struck::Decor(0),
            key: 1,
            riders: [None; 2],
            min: DVec3::new(4.0, 49.0, 0.0),
            max: DVec3::new(4.1, 51.0, 1.0),
            mob_proof: true,
            mannequin: None,
        };
        let cause = crate::simulation::damage::Cause::SKELETON_ARROW;
        let (mut rng, mut events) = (Rng::new(3), Vec::new());
        let mut a = Arrow::mob_shot(DVec3::new(0.5, 50.0, 0.5), DVec3::X * 30.0, cause, 9);
        let mut before = a.velocity();
        for _ in 0..10 {
            before = a.velocity();
            assert!(a.update(
                &mut ProjectileTick::at(&world, &sky_ctx(), &mut mobs, &Default::default(), &mut rng, &mut events),
                std::slice::from_ref(&painting),
                None
            ));
            if a.velocity().x < 0.0 {
                break;
            }
        }
        assert!((a.velocity().x + before.x * 0.1).abs() < 1e-9, "a tenth of {before} back: {}", a.velocity());
        let (yaw, _) = a.rot.unwrap();
        assert!((90.0 + 170.0..=90.0 + 190.0).contains(&yaw), "turned about: {yaw}");
        let (target, _) = rotation_of(a.velocity());
        assert!(a.update(
            &mut ProjectileTick::at(&world, &sky_ctx(), &mut mobs, &Default::default(), &mut rng, &mut events),
            &[painting],
            None
        ));
        let (eased, _) = a.rot.unwrap();
        let want = lerp_rotation(yaw, target);
        assert!((eased - want).abs() < 1e-3, "eased from {yaw} toward {target}: {eased}");
    }

    /// v1.0 gap Track 8c: a mob whose `hurtServer` refuses an arrow (a
    /// charging Wither, an armored one at half health, a shut shulker)
    /// bounces it back at a tenth of its speed, turned about, and takes
    /// nothing: no damage, no fire, no event. A burning arrow sets an
    /// enderman alight as it dodges, and flies on through.
    #[test]
    fn mobs_that_refuse_an_arrow_bounce_it_back() {
        let world = Grid::flat(0);
        type Setup = fn(&mut Mob);
        let setups: [(MobKind, Setup); 3] = [
            (MobKind::Wither, |m| m.health = crate::entity::wither::MAX_HEALTH / 2.0),
            (MobKind::Wither, |m| m.wither.as_mut().unwrap().invul = 100),
            (MobKind::Shulker, |_| {}),
        ];
        for (kind, setup) in setups {
            let mut mob = Mob::new(kind, DVec3::new(5.5, 49.5, 0.5), 0.0);
            mob.uid = 3;
            setup(&mut mob);
            if let Some(s) = mob.shulker.as_ref() {
                assert!(s.closed(), "a new shulker is shut");
            }
            let health = mob.health;
            let mut mobs = vec![mob];
            let (mut rng, mut events) = (Rng::new(5), Vec::new());
            let mut a = Arrow::shot(DVec3::new(0.5, 50.2, 0.5), DVec3::X, 1.0, true);
            a.fire = 100;
            let mut before = a.velocity();
            for _ in 0..10 {
                before = a.velocity();
                assert!(
                    a.update(
                        &mut ProjectileTick::at(
                            &world,
                            &sky_ctx(),
                            &mut mobs,
                            &Default::default(),
                            &mut rng,
                            &mut events,
                        ),
                        &[],
                        None
                    ),
                    "{kind:?}"
                );
                if a.velocity().x < 0.0 {
                    break;
                }
            }
            assert!((a.velocity().x + before.x * 0.1).abs() < 1e-9, "{kind:?}: a tenth back: {}", a.velocity());
            assert_eq!(mobs[0].health, health, "{kind:?} took nothing");
            assert!(!mobs[0].burning, "{kind:?}: the fire is put back");
            assert!(events.iter().all(|e| !matches!(e, EntityEvent::MobShot { .. })), "{kind:?}");
        }

        // An enderman dodges and the arrow flies on, having set it alight.
        let mut mobs = vec![Mob::new(MobKind::Enderman, DVec3::new(5.5, 49.0, 0.5), 0.0)];
        let (mut rng, mut events) = (Rng::new(5), Vec::new());
        let mut a = Arrow::shot(DVec3::new(0.5, 50.2, 0.5), DVec3::X, 1.0, true);
        a.fire = 100;
        for _ in 0..4 {
            assert!(a.update(
                &mut ProjectileTick::at(&world, &sky_ctx(), &mut mobs, &Default::default(), &mut rng, &mut events),
                &[],
                None
            ));
        }
        assert!(a.pos.x > 7.0 && a.velocity().x > 0.0, "it flew on: {}", a.pos);
        assert!(mobs[0].teleport_pending && mobs[0].burning);
        assert_eq!(mobs[0].health, MobKind::Enderman.max_health());
    }

    /// v1.0 gap Track 8b: fire sets an arrow alight for 8 seconds and lava
    /// for 15 (`FIRE_IGNITE`, `LAVA_IGNITE`); water puts it out, Flame's
    /// fire too, and so does rain (`isInWaterOrRain`, `isInRain`).
    #[test]
    fn fire_and_lava_light_arrows_and_water_and_rain_put_them_out() {
        let fly = |world: &dyn Fn(&mut Arrow, &mut Rng, &mut Vec<EntityEvent>), flame: bool| {
            let mut a = Arrow::shot(DVec3::new(0.5, 50.2, 0.5), DVec3::X, 1.0, true);
            if flame {
                a.enchants.set(crate::enchant::Enchantment::Flame, 1);
            }
            let (mut rng, mut events) = (Rng::new(1), Vec::new());
            world(&mut a, &mut rng, &mut events);
            a
        };
        let through = |block: Block| {
            move |a: &mut Arrow, rng: &mut Rng, events: &mut Vec<EntityEvent>| {
                let mut world = Grid::flat(0);
                world.set(IVec3::new(3, 50, 0), block);
                for _ in 0..3 {
                    a.update(
                        &mut ProjectileTick::at(&world, &sky_ctx(), &mut [], &Default::default(), rng, events),
                        &[],
                        None,
                    );
                }
            }
        };
        let a = fly(&through(Block::FIRE), false);
        assert!(a.burning() && (155..=160).contains(&a.fire), "fire: {}", a.fire);
        let a = fly(&through(Block::LAVA), false);
        assert!(a.burning() && (295..=300).contains(&a.fire), "lava: {}", a.fire);
        let a = fly(&through(Block::WATER), true);
        assert!(!a.burning(), "water puts out Flame");
        let a = fly(&through(Block::STONE), true);
        assert!(a.burning(), "Flame burns on otherwise");
        let a = fly(
            &|a: &mut Arrow, rng: &mut Rng, events: &mut Vec<EntityEvent>| {
                a.update(
                    &mut ProjectileTick::at(
                        &Rainy(Grid::flat(0)),
                        &sky_ctx(),
                        &mut [],
                        &Default::default(),
                        rng,
                        events,
                    ),
                    &[],
                    None,
                );
            },
            true,
        );
        assert!(!a.burning(), "rain puts out Flame");
    }

    /// v1.0 gap Track 8b: `CampfireBlock` and `TntBlock.onProjectileHit`:
    /// a burning arrow's hit on a campfire or TNT is reported, with whether
    /// a mob shot it (`mayInteract`); a cold arrow's isn't.
    #[test]
    fn burning_arrows_report_campfires_and_tnt() {
        use crate::world::block::Facing;
        use crate::world::utilities::{Campfire, campfire};
        let fire = campfire(Campfire { soul: false, lit: false, signal: false, wet: false, facing: Facing::North });
        for block in [Block::TNT, fire] {
            for (flame, mob) in [(true, false), (true, true), (false, false)] {
                let mut world = Grid::flat(0);
                world.set(IVec3::new(4, 50, 0), block);
                let mut a = Arrow::shot(DVec3::new(0.5, 50.2, 0.5), DVec3::X, 1.0, true);
                if mob {
                    a.shooter = Some(5);
                }
                if flame {
                    a.enchants.set(crate::enchant::Enchantment::Flame, 1);
                }
                let (mut rng, mut events) = (Rng::new(1), Vec::new());
                for _ in 0..4 {
                    a.update(
                        &mut ProjectileTick::at(
                            &world,
                            &sky_ctx(),
                            &mut [],
                            &Default::default(),
                            &mut rng,
                            &mut events,
                        ),
                        &[],
                        None,
                    );
                }
                assert!(a.is_stuck());
                let hit = events.iter().find_map(|e| match *e {
                    EntityEvent::ProjectileBlockHit { cell, burning, mob_owned, .. } => {
                        Some((cell, burning, mob_owned))
                    }
                    _ => None,
                });
                let want = flame.then_some((IVec3::new(4, 50, 0), true, mob));
                assert_eq!(hit, want, "{block:?} flame {flame} mob {mob}");
            }
        }
    }

    #[test]
    fn embedded_potion_contents_expire_after_six_hundred_ticks() {
        let mut a = Arrow::shot(DVec3::new(0.5, 9.5, 0.5), DVec3::X, 1., true);
        a.stuck = true;
        a.age = 29.9;
        a.potion = crate::potion::Potion::from_id("poison");
        a.tipped = true;
        let ctx = Ctx::overworld(Vec::new(), 0.);
        let w = Grid::flat(10);
        let mut rng = Rng::new(5);
        let mut events = Vec::new();
        a.update(&mut ProjectileTick::at(&w, &ctx, &mut [], &Default::default(), &mut rng, &mut events), &[], None);
        assert!(a.potion.is_some());
        a.update(&mut ProjectileTick::at(&w, &ctx, &mut [], &Default::default(), &mut rng, &mut events), &[], None);
        assert!(a.potion.is_none());
        assert_eq!(a.pickup_stack().item, crate::item::Item::ARROW);
    }
}
