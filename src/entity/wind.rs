//! Wind bursts (Java 26.3 `AbstractWindCharge.explode`, `WindCharge`,
//! `BreezeWindCharge` and `ServerExplosion` with `TRIGGER_BLOCK`): a blast
//! that hurts nothing, knocks entities away and works doors, trapdoors,
//! fence gates, buttons, levers, bells and lit candles in its rays.
//!
//! [`wind_burst`] is the shared entry point: wind charges call it, and
//! the mace's Wind Burst enchantment (Track D) can call it with its own
//! radius and knockback through [`WindBurst::new`].
use glam::{DVec3, IVec3};

use super::{Entities, PlayerId};
use crate::physics::BlockSource;
use crate::world::World;
use crate::world::vibration::{EventSource, GameEvent};

/// `WindCharge.RADIUS` and its calculator's knockback multiplier.
pub const CHARGE_RADIUS: f32 = 1.2;
pub const CHARGE_KNOCKBACK: f32 = 1.22;
/// `BreezeWindCharge.RADIUS`; the default knockback multiplier.
pub const BREEZE_RADIUS: f32 = 3.0;
pub const BREEZE_KNOCKBACK: f32 = 1.0;
pub const COOLDOWN_TICKS: u32 = 10;
/// `Shoot.PROJECTILE_MOVEMENT_SCALE`: a breeze's charge flies 0.7 a tick.
pub const BREEZE_SPEED: f64 = 0.7 * 20.0;
/// `AbstractWindCharge.onHitEntity`: one point of wind charge damage.
pub const HIT_DAMAGE: f32 = 1.0;
/// `LivingEntity.setIgnoreFallDamageFromCurrentImpulse`: grace ticks.
pub const IMPULSE_GRACE: u32 = 40;

/// One wind burst.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindBurst {
    /// `ServerLevel.explode` omits the sound of a silent source.
    pub silent: bool,
    pub center: DVec3,
    pub radius: f32,
    /// The calculator's knockback multiplier.
    pub knockback: f32,
    /// A player's `WIND_CHARGE` (`ServerPlayer.onExplosionHit`): players
    /// it hits measure their next fall from where they were hit.
    pub resets_fall: bool,
    /// The player who threw it, for the mobs it angers.
    pub owner: Option<PlayerId>,
}

impl WindBurst {
    pub const fn new(center: DVec3, radius: f32, knockback: f32, resets_fall: bool, owner: Option<PlayerId>) -> Self {
        Self { center, radius, knockback, resets_fall, owner, silent: false }
    }

    /// A player's wind charge bursting at `center`.
    pub const fn charge(center: DVec3, owner: Option<PlayerId>) -> Self {
        Self::new(center, CHARGE_RADIUS, CHARGE_KNOCKBACK, true, owner)
    }

    /// A breeze's wind charge.
    pub const fn breeze(center: DVec3) -> Self {
        Self::new(center, BREEZE_RADIUS, BREEZE_KNOCKBACK, false, None)
    }

    /// `ServerExplosion.hurtEntities`' push on an entity whose feet are at
    /// `pos`, eye at `eye_y` and box `min..max`: blocks per second, or
    /// `None` out of reach. `resistance` is the explosion knockback
    /// resistance of living entities.
    pub fn push<W: BlockSource + ?Sized>(
        &self,
        world: &W,
        pos: DVec3,
        eye_y: f64,
        (min, max): (DVec3, DVec3),
        resistance: f64,
    ) -> Option<DVec3> {
        let diameter = f64::from(self.radius) * 2.0;
        let d = pos.distance(self.center) / diameter;
        if d > 1.0 {
            return None;
        }
        let dir = DVec3::new(pos.x - self.center.x, eye_y - self.center.y, pos.z - self.center.z);
        if dir.length_squared() == 0.0 {
            return None;
        }
        let exposure = f64::from(crate::world::explosion::seen_percent(world, self.center, min, max));
        let knockback = (1.0 - d) * exposure * f64::from(self.knockback) * (1.0 - resistance.clamp(0.0, 1.0));
        Some(dir.normalize() * knockback * crate::knockback::TICK_RATE)
    }
}

impl Entities {
    /// Pushes every living mob the burst reaches; nothing is hurt. Items,
    /// orbs and decorations ignore wind (`shouldAffectBlocklikeEntities` is
    /// false for wind charge sources).
    pub fn wind_blast<W: BlockSource + ?Sized>(&mut self, world: &W, burst: &WindBurst) {
        let reach = f64::from(burst.radius) * 2.0;
        for m in &mut self.mobs {
            if m.ignores_explosion() || m.pos.distance(burst.center) > reach {
                continue;
            }
            let Some(resistance) = m.explosion_push_resistance() else { continue };
            if let Some(push) = burst.push(world, m.pos, m.look_eye().y, m.aabb(), resistance) {
                m.vel += push;
            }
        }
        // v1.0 gap Track 4c: the dragons too (their parts' pushes are lost
        // when they're placed again).
        if let Some(fight) = &mut self.fight {
            fight.wind_burst(world, burst);
        }
        self.wild_dragons.wind_burst(world, burst);
        // v1.2 Track 7: Java's gust emitters (`ServerLevel.explode`'s
        // particle: `gust_emitter_small` when `Explosion.isSmall`, a radius
        // under 2 as a player's charge has, else `gust_emitter_large`, as a
        // breeze's), in place of the earlier white puffs.
        let large = burst.radius >= 2.0;
        self.particles.push(crate::particles::Request::GustEmitter { pos: burst.center, large });
    }
}

impl World {
    /// `TRIGGER_BLOCK` on the blast's cells: wind charges open and close
    /// wooden and copper doors, trapdoors and fence gates, press buttons,
    /// flip levers, ring bells and put out candles. Nothing breaks.
    pub fn wind_trigger(&mut self, burst: &WindBurst) -> usize {
        use crate::world::redstone_blocks::{self as r, Component};
        let cells = self.wind_exploded_cells(burst.center, burst.radius);
        let mut triggered = 0;
        let mut doors_done: Vec<IVec3> = Vec::new();
        for p in cells {
            let Some(b) = self.get_block(p) else { continue };
            if b.base() == crate::world::block::Block::BELL {
                triggered += usize::from(self.ring_bell(p));
                continue;
            }
            // v1.2 Track 6 (FOO-01b): `BeehiveBlock.onExplosionHit` angers
            // the bees around whatever the blast's interaction.
            if crate::world::bees::hive(b).is_some() {
                self.hive_hit_by_explosion(p);
                continue;
            }
            if crate::world::colour_blocks::candle::is_lit(b) {
                triggered += usize::from(self.extinguish_candle(p));
                continue;
            }
            match r::component(b) {
                Some(Component::Trapdoor { iron: false, .. } | Component::Lever { .. })
                | Some(Component::Button { on: false, .. }) => {
                    triggered += usize::from(self.use_redstone(p));
                    continue;
                }
                Some(Component::IronDoor { .. } | Component::Trapdoor { iron: true, .. }) => continue,
                _ => {}
            }
            if b.is_door() || matches!(b.shaped(), Some(crate::world::block::Shaped::Gate { .. })) {
                // Both halves of a door share one toggle.
                let lower = if matches!(b.shaped(), Some(crate::world::block::Shaped::Door { upper: true, .. })) {
                    p - IVec3::Y
                } else {
                    p
                };
                if doors_done.contains(&lower) {
                    continue;
                }
                doors_done.push(lower);
                let forward = (p.as_dvec3() + DVec3::splat(0.5) - burst.center).as_vec3();
                if let Some(open) = crate::session::interact::toggle_door(self, p, forward) {
                    triggered += 1;
                    // `DoorBlock` / `FenceGateBlock.onExplosionHit`: no source.
                    let event = if open { GameEvent::BlockOpen } else { GameEvent::BlockClose };
                    self.emit_block_event(lower, event, EventSource::NONE, None);
                }
            }
        }
        triggered
    }
}

/// The whole burst: block triggers, mobs and the given players. Players
/// in Spectator, or flying in Creative, are not pushed.
pub fn wind_burst(
    world: &mut World,
    entities: &mut Entities,
    sessions: &mut [&mut crate::session::PlayerSession],
    burst: &WindBurst,
) {
    entities.wind_blast(world, burst);
    for s in sessions.iter_mut() {
        if let Some(push) = player_push(world, s, burst) {
            s.player.vel += push;
            s.player.on_ground = false;
            s.blown_by(if burst.resets_fall { "wind charge" } else { "breeze wind charge" });
            if burst.resets_fall {
                s.vitals.wind_impulse(s.player.pos.y, IMPULSE_GRACE);
            }
        }
    }
    world.wind_trigger(burst);
}

/// The push a player takes, if any.
pub fn player_push<W: BlockSource + ?Sized>(
    world: &W,
    s: &crate::session::PlayerSession,
    burst: &WindBurst,
) -> Option<DVec3> {
    use crate::rules::GameMode;
    if s.mode == GameMode::Spectator || (s.mode.is_creative() && s.player.flying) || s.vitals.is_dead() {
        return None;
    }
    let p = &s.player;
    let resistance = s.explosion_knockback_resistance();
    burst.push(world, p.pos, p.eye().y, p.collision_shape().aabb(p.pos), resistance)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Mob, MobKind, attributes, equipment::Slot, flags::Flag, nether, warden};
    use crate::physics::test_util::Grid;
    use crate::world::redstone_blocks as r;

    #[test]
    fn a_burst_pushes_away_without_hurting() {
        let world = Grid::flat(0);
        let mut e = Entities::new(1);
        e.mobs.push(Mob::new(MobKind::Zombie, DVec3::new(1.5, 0.0, 0.5), 0.0));
        let burst = WindBurst::charge(DVec3::new(0.5, 0.5, 0.5), None);
        e.wind_blast(&world, &burst);
        let m = &e.mobs[0];
        assert_eq!(m.health, MobKind::Zombie.max_health());
        assert!(m.vel.x > 0.0 && m.vel.y > 0.0, "{}", m.vel);
        // Out of reach (2 x 1.2 blocks) nothing moves.
        let far = WindBurst::charge(DVec3::new(10.5, 0.5, 0.5), None);
        let before = e.mobs[0].vel;
        e.wind_blast(&world, &far);
        assert_eq!(e.mobs[0].vel, before);
        // A breeze's burst is wider (radius 3) at multiplier 1.
        let b = WindBurst::breeze(DVec3::ZERO);
        assert_eq!((b.radius, b.knockback, b.resets_fall), (3.0, 1.0, false));
        assert_eq!(WindBurst::charge(DVec3::ZERO, None).knockback, 1.22);
    }

    #[test]
    fn charges_and_damaging_blasts_use_the_same_mob_attribute_after_reload() {
        let world = Grid::flat(0);
        let center = DVec3::Y;
        let mut m = Mob::new(MobKind::Nautilus, center + DVec3::X, 0.0);
        let mut armor = crate::inventory::Stack::new(crate::equipment::NETHERITE_NAUTILUS_ARMOR, 1);
        armor.enchants = armor.enchants.with(crate::enchant::Enchantment::BlastProtection, 2);
        m.set_worn(Slot::Body, Some(armor));
        let held = crate::agent::item_argument::parse(
            r#"stick[attribute_modifiers=[{type:"explosion_knockback_resistance",amount:0.125,operation:"add_value",id:"test:shield",slot:"mainhand"}]]"#,
        )
        .unwrap();
        m.set_worn(Slot::MainHand, Some(held));
        let d = attributes::by_id("explosion_knockback_resistance").unwrap();
        let changes = m.attributes.get_or_insert_with(Default::default);
        changes.set_base(d, 0.125);
        assert!(changes.add_modifier(
            d,
            attributes::Modifier {
                id: "test:boost".into(),
                amount: 0.25,
                operation: attributes::Operation::AddMultipliedBase,
            }
        ));
        // Base, Blast Protection and the stick add before the multiplier.
        // Neither the nautilus's 0.3 nor netherite's 0.1 resists a blast.
        let resistance = (0.125 + f64::from(0.3_f32) + 0.125) * 1.25;
        m.sync_gear();
        assert_eq!(m.attribute_value(d.id), resistance);
        let mut e = Entities::new(3);
        e.mobs.push(nether::load_mob(&nether::save_mob(&m)).unwrap());
        e.mobs[0].sync_gear();
        assert_eq!(e.mobs[0].attribute_value(d.id), resistance);
        let dir = (e.mobs[0].look_eye() - center).normalize();
        let expected = |power: f64| dir * power * (1.0 - resistance) * crate::knockback::TICK_RATE;
        let health = e.mobs[0].health;
        for burst in [WindBurst::charge(center, None), WindBurst::breeze(center)] {
            let old = e.mobs[0].vel;
            e.wind_blast(&world, &burst);
            let power = (1.0 - 1.0 / f64::from(2.0 * burst.radius)) * f64::from(burst.knockback);
            assert!((e.mobs[0].vel - old - expected(power)).length() < 1e-9);
            assert_eq!(e.mobs[0].health, health);
        }
        let old = e.mobs[0].vel;
        e.explode(&world, center, 1.0);
        assert!((e.mobs[0].vel - old - expected(0.5)).length() < 1e-9);
        assert!(e.mobs[0].health < health);
        // A second blast during the damage cooldown still adds its impulse.
        let (old, health) = (e.mobs[0].vel, e.mobs[0].health);
        e.wither_blast_mobs(&world, center, 1.0, true, &mut Vec::new());
        assert!((e.mobs[0].vel - old - expected(0.5)).length() < 1e-9);
        assert_eq!(e.mobs[0].health, health);
    }

    #[test]
    fn wolf_body_armor_modifiers_apply_until_the_armor_is_removed() {
        use crate::entity::wolf_armor::Use;
        use crate::inventory::Stack;
        use crate::item::Item;

        let world = Grid::flat(0);
        let center = DVec3::Y;
        let mut e = Entities::new(4);
        let mut wolf = Mob::new(MobKind::Wolf, center + DVec3::X * 3.0, 0.0);
        wolf.animal.as_mut().unwrap().owner = Some(PlayerId::HOST);
        e.mobs.push(wolf);
        let armor = crate::agent::item_argument::parse(
            r#"wolf_armor[attribute_modifiers=[{type:"explosion_knockback_resistance",amount:0.5,operation:"add_value",id:"test:coat",slot:"body"}]]"#,
        )
        .unwrap();
        for (item, action, impulse) in [(armor, Use::Equip, 0.25), (Stack::new(Item::SHEARS, 1), Use::Remove, 0.5)] {
            assert_eq!(e.use_wolf_armor(0, Some(item), PlayerId::HOST, false), Some(action));
            e.mobs[0].sync_gear();
            let before = e.mobs[0].vel;
            e.wind_blast(&world, &WindBurst::breeze(center));
            let change = (e.mobs[0].vel - before).length();
            assert!((change - impulse * crate::knockback::TICK_RATE).abs() < 1e-9);
        }
    }

    #[test]
    fn explosions_check_damage_and_push_exemptions_separately() {
        let world = Grid::flat(0);
        let center = DVec3::Y;
        let pos = center + DVec3::X;
        let check = |mut m: Mob, hurt: bool, pushed: bool| {
            let mut e = Entities::new(4);
            let old = DVec3::new(1.0, 0.0, -2.0);
            let health = m.health;
            m.vel = old;
            m.on_ground = true;
            e.mobs.push(m);
            e.wind_blast(&world, &WindBurst::breeze(center));
            let after_wind = e.mobs[0].vel;
            assert_eq!(after_wind != old, pushed);
            assert!(e.mobs[0].on_ground);
            assert_eq!(e.mobs[0].health, health);
            let by = crate::entity::trident::Owner::Player(PlayerId::HOST);
            e.explode_by(&world, center, 1.0, (true, true), Some(by));
            let m = &e.mobs[0];
            let impulse = if pushed { 0.5 * crate::knockback::TICK_RATE } else { 0.0 };
            assert!(((m.vel - after_wind).length() - impulse).abs() < 1e-9, "{:?}", m.kind);
            assert_eq!(m.health < health, hurt, "{:?}", m.kind);
            assert_eq!(m.player_hit_left > 0.0, hurt, "{:?}", m.kind);
        };
        // Full resistance and passengers still take damage.
        let mut resistant = Mob::new(MobKind::Cow, pos, 0.0);
        let d = attributes::by_id("explosion_knockback_resistance").unwrap();
        resistant.attributes.get_or_insert_with(Default::default).set_base(d, 1.0);
        check(resistant, true, false);
        let mut passenger = Mob::new(MobKind::Cow, pos, 0.0);
        passenger.riding = Some(1);
        check(passenger, true, false);
        // Invulnerability and a charging Wither refuse only the damage.
        let mut invulnerable = Mob::new(MobKind::Cow, pos, 0.0);
        invulnerable.flags.set(Flag::Invulnerable, true);
        check(invulnerable, false, true);
        let mut wither = Mob::new(MobKind::Wither, pos, 0.0);
        wither.wither.as_mut().unwrap().invul = 1;
        check(wither, false, true);
        // A standing warden's ordinary knockback resistance is irrelevant.
        check(Mob::new(MobKind::Warden, pos, 0.0), true, true);
        for pose in [warden::DIGGING, warden::EMERGING] {
            let mut m = Mob::new(MobKind::Warden, pos, 0.0);
            m.warden.as_mut().unwrap().pose = pose;
            check(m, false, false);
        }
    }

    #[test]
    fn bursts_flip_levers_and_open_wooden_trapdoors() {
        let g = std::sync::Arc::new(crate::world::terrain::Generator::new(4));
        let mut w = World::new_headless(g, Default::default(), 2);
        for x in -1..=1 {
            for z in -1..=1 {
                w.load_test_column(glam::IVec2::new(x, z), 63);
            }
        }
        let lever = IVec3::new(4, 64, 4);
        let trapdoor = IVec3::new(5, 64, 4);
        w.set_block(lever, r::lever(0, false));
        let closed = r::trapdoor(crate::world::block::Facing::North, false, false, false);
        w.set_block(trapdoor, closed);
        let floor = w.get_block(IVec3::new(4, 63, 4));
        let n = w.wind_trigger(&WindBurst::charge(DVec3::new(4.9, 64.5, 5.2), None));
        assert!(n >= 2, "{n}");
        assert_eq!(r::component(w.get_block(lever).unwrap()), Some(r::Component::Lever { mount: 0, on: true }));
        assert!(matches!(
            r::component(w.get_block(trapdoor).unwrap()),
            Some(r::Component::Trapdoor { open: true, .. })
        ));
        // Nothing breaks.
        assert_eq!(w.get_block(IVec3::new(4, 63, 4)), floor);
    }

    #[test]
    fn wind_rays_pass_through_blocks_only_bedrock_stops() {
        // `#blocks_wind_charge_explosions` is the only resistance: a lever
        // behind stone (resistance 6, more than a charge's whole ray) flips.
        let g = std::sync::Arc::new(crate::world::terrain::Generator::new(4));
        let mut w = World::new_headless(g, Default::default(), 2);
        for x in -1..=1 {
            for z in -1..=1 {
                w.load_test_column(glam::IVec2::new(x, z), 63);
            }
        }
        let lever = IVec3::new(6, 64, 4);
        w.set_block(IVec3::new(5, 64, 4), crate::world::block::Block::STONE);
        w.set_block(lever, r::lever(0, false));
        let center = DVec3::new(4.5, 64.5, 4.5);
        let mut flipped = false;
        for _ in 0..8 {
            w.wind_trigger(&WindBurst::charge(center, None));
            flipped |= matches!(r::component(w.get_block(lever).unwrap()), Some(r::Component::Lever { on: true, .. }));
        }
        assert!(flipped, "a wind charge reaches the lever through stone");
        assert!(w.wind_exploded_cells(center, CHARGE_RADIUS).contains(&IVec3::new(5, 64, 4)));
        w.set_block(IVec3::new(5, 64, 4), crate::world::block::Block::BEDROCK);
        assert!(!w.wind_exploded_cells(center, CHARGE_RADIUS).contains(&lever));
    }

    #[test]
    fn wind_impulse_spares_falls_that_end_above_the_hit() {
        use crate::simulation::survival::Vitals;
        let mut v = Vitals::default();
        v.wind_impulse(64.0, IMPULSE_GRACE);
        assert_eq!(v.impulse_impact_y(), Some(64.0));
        assert_eq!(v.impulse_grace, IMPULSE_GRACE);
    }
}
