//! v1.10 Track 5 (UX-02): `Entity.doWaterSplashEffect` for the entities
//! that aren't mobs: dropped items, projectiles (arrows, tridents, thrown
//! snowballs, eggs, ice balls, pearls, potions and wind charges, eyes of
//! ender, fishing bobbers, fireballs and wither skulls, and from v1.12
//! Track 7 firework rockets), primed TNT, minecarts and boats. Each
//! splashes when it enters water
//! (`updateFluidInteraction`'s `forEnteredFluids`: not in water a tick
//! ago, in it now, by `EntityFluidInteraction`'s test on its box shrunk by
//! 0.001: a water surface at or above the box's bottom), with
//! `entity.generic.splash` (`getSwimSplashSound` and
//! `getSwimHighSpeedSplashSound` are both it for these), `1 + width × 20`
//! bubbles and as many splashes, and the `splash` game event. Experience
//! orbs (`onEnterFluid` does nothing), area effect clouds and falling
//! blocks (no `baseTick`) stay silent, as Java's do. v1.12 Track 7: the
//! bubbles and splashes start at 26.4's water surface
//! ([`crate::player::fluid::splash_top`]).
//!
//! The sound's volume is the speed `min(1, √(x² × 0.2 + y² + z² × 0.2) ×
//! 0.2)` of the entity's movement, its pitch `1 ± 0.4`; a boat with a
//! rider takes the rider's movement at 0.9, which riding zeroes (Java's
//! `rideTick`), so it sounds at volume 0. The category is `AMBIENT` for an
//! item, `NEUTRAL` for the rest (the shulker bullet's `HOSTILE` has no
//! entity here).
use super::*;

/// One entity's movement over the last tick: where it was, where it is,
/// its box and whether it is an item (whose sounds are `AMBIENT`).
#[derive(Clone, Copy, Debug)]
pub(super) struct Mover {
    pub previous: DVec3,
    pub pos: DVec3,
    /// Java's `dimensions.width()` (square) and height.
    pub width: f64,
    pub height: f64,
    pub item: bool,
    silent: bool,
}

impl Mover {
    fn new(previous: DVec3, pos: DVec3, width: f64, height: f64) -> Self {
        Self { previous, pos, width, height, item: false, silent: false }
    }

    fn flags(mut self, data: &flags::MapData) -> Self {
        self.silent = data.has(flags::Flag::Silent);
        self
    }
}

/// `EntityFluidInteraction`'s water test for a box `width` across and
/// `height` high standing at `pos`.
pub(super) fn in_water<W: BlockSource + ?Sized>(world: &W, pos: DVec3, width: f64, height: f64) -> bool {
    let (min, max) = crate::physics::Shape::new(width / 2.0, height).aabb(pos);
    crate::player::fluid::contact(world, min, max, pos, false).in_water()
}

/// v1.12 Track 7: [`crate::player::fluid::splash_top`] for a box `width`
/// across and `height` high standing at `pos`.
pub(super) fn splash_top<W: BlockSource + ?Sized>(world: &W, pos: DVec3, width: f64, height: f64) -> f64 {
    let (min, max) = crate::physics::Shape::new(width / 2.0, height).aabb(pos);
    crate::player::fluid::splash_top(world, min, max, pos)
}

/// `doWaterSplashEffect`'s sound speed for a `movement` (blocks a tick)
/// and volume modifier (0.2 for the entity's own movement, 0.9 for a
/// rider's).
pub(super) fn splash_speed(movement: DVec3, modifier: f32) -> f32 {
    let m = movement.as_vec3();
    ((m.x * m.x * 0.2 + m.y * m.y + m.z * m.z * 0.2).sqrt() * modifier).min(1.0)
}

impl Entities {
    /// The splashes of every non-mob entity this tick moved into water.
    pub(super) fn non_mob_splashes<W: BlockSource + ?Sized>(&mut self, world: &W, events: &mut Vec<EntityEvent>) {
        let mut movers: Vec<Mover> = Vec::new();
        // `EntityType` sizes: arrows and tridents 0.5, thrown items,
        // bobbers and firework rockets 0.25, small fireballs, wither skulls
        // and wind charges 0.3125, a ghast's fireball 1, primed TNT 0.98.
        movers.extend(self.arrows.iter().map(|a| Mover::new(a.previous_pos, a.pos, 0.5, 0.5).flags(&a.map_data)));
        movers.extend(self.tridents.iter().map(|t| Mover::new(t.previous_pos, t.pos, 0.5, 0.5).flags(&t.map_data)));
        movers.extend(
            self.pearls.iter().map(|p| Mover::new(p.previous_pos, p.pos, 0.25, 0.25).flags(&p.identity.map_data)),
        );
        movers.extend(
            self.potions.iter().map(|p| Mover::new(p.previous_pos, p.pos, 0.25, 0.25).flags(&p.identity.map_data)),
        );
        movers.extend(self.thrown.iter().map(|t| {
            let size = t.kind.size();
            Mover::new(t.previous_pos, t.pos, size, size).flags(&t.identity.map_data)
        }));
        movers.extend(self.bobbers.iter().map(|b| Mover::new(b.previous_pos, b.pos, 0.25, 0.25)));
        movers.extend(
            self.eyes.iter().map(|e| Mover::new(e.previous_pos, e.pos, 0.25, 0.25).flags(&e.identity.map_data)),
        );
        movers.extend(self.fireballs.iter().map(|f| {
            let size = if f.is_large() { 1.0 } else { 0.3125 };
            Mover::new(f.previous_pos, f.pos, size, size).flags(&f.identity.map_data)
        }));
        movers.extend(
            self.wither_skulls
                .iter()
                .map(|k| Mover::new(k.previous_pos, k.pos, 0.3125, 0.3125).flags(&k.identity.map_data)),
        );
        movers.extend(self.tnt.iter().map(|t| Mover::new(t.previous_pos, t.pos, 0.98, 0.98).flags(&t.map_data)));
        // v1.12 Track 7: `FireworkRocketEntity.tick` takes `Projectile.tick`'s
        // `baseTick`, a glider's rocket too.
        movers.extend(
            self.fireworks.iter().map(|r| Mover::new(r.previous_pos, r.pos, 0.25, 0.25).flags(&r.identity.map_data)),
        );
        movers.extend(
            self.items
                .iter()
                .map(|i| Mover { item: true, ..Mover::new(i.previous_pos, i.pos, 0.25, 0.25).flags(&i.map_data) }),
        );
        for m in movers {
            if m.pos == m.previous {
                continue;
            }
            if !in_water(world, m.previous, m.width, m.height) && in_water(world, m.pos, m.width, m.height) {
                let movement = m.pos - m.previous;
                let top = splash_top(world, m.pos, m.width, m.height);
                let volume = if m.silent { 0.0 } else { splash_speed(movement, 0.2) };
                self.water_splash(m.pos, m.width, movement, top, volume, m.item, events);
                self.sculk.post(
                    m.pos,
                    crate::world::vibration::GameEvent::Splash,
                    crate::world::vibration::EventSource::NONE,
                    None,
                );
            }
        }
    }

    /// `doWaterSplashEffect` at `pos` for a body `width` across moving by
    /// `movement`: the sound at `volume` (none at 0) and the particles, at
    /// the height `top` ([`splash_top`]).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn water_splash(
        &mut self,
        pos: DVec3,
        width: f64,
        movement: DVec3,
        top: f64,
        volume: f32,
        item: bool,
        events: &mut Vec<EntityEvent>,
    ) {
        let spread = self.rng.next_f32() - self.rng.next_f32();
        let pitch = 1.0 + spread * 0.4;
        if volume > 0.0 {
            let sound = MobSound::EntitySplash {
                ambient: item,
                volume: (volume * 1000.0) as u16,
                pitch: (pitch * 1000.0) as u16,
            };
            events.push(EntityEvent::Sound { sound, pos });
        }
        self.splash_particles(pos, width, movement, top);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::vibration::GameEvent;

    /// A pool of water three deep over stone, 9 × 9 round the origin.
    fn pool() -> crate::physics::test_util::Grid {
        let mut g = crate::physics::test_util::Grid::flat(0);
        for x in -4..=4 {
            for z in -4..=4 {
                for y in 0..3 {
                    g.set(IVec3::new(x, y, z), Block::WATER);
                }
            }
        }
        g
    }

    #[test]
    fn silent_splash_still_posts_the_game_event_and_emits_particles() {
        let mut e = Entities::new(2);
        let mut tnt = tnt::PrimedTnt::new(DVec3::Y * 2.0, -DVec3::Y, 2.);
        tnt.previous_pos = DVec3::Y * 4.;
        tnt.map_data.flags.set(flags::Flag::Silent, true);
        e.tnt.push(tnt);
        let mut snowball =
            super::super::thrown::Thrown::stationary(super::super::thrown::Kind::Snowball, DVec3::Y * 2.);
        snowball.previous_pos = DVec3::Y * 4.;
        snowball.identity.map_data.flags.set(flags::Flag::Silent, true);
        e.thrown.push(snowball);
        let mut events = Vec::new();
        e.non_mob_splashes(&pool(), &mut events);
        assert!(events.is_empty());
        assert_eq!(e.sculk.events.iter().filter(|(_, event, ..)| *event == GameEvent::Splash).count(), 2);
        assert!(e.particles.drain().any(|r| matches!(r, crate::particles::Request::Burst(_))));
    }

    /// An item and primed TNT dropped into water each splash once as they
    /// enter it: `entity.generic.splash` (the item's `AMBIENT`, the TNT's
    /// `NEUTRAL`) at their speed's volume and `1 ± 0.4`, `1 + width × 20`
    /// bubbles and splashes (an item's 0.25: 6; the TNT's 0.98: 21), and
    /// the `splash` game event.
    #[test]
    fn items_and_tnt_splash_as_they_enter_water() {
        let w = pool();
        let mut e = Entities::new(5);
        let stack = crate::inventory::Stack::new(crate::item::Item::from_block(Block::STONE), 1);
        let item = item::ItemEntity::new(stack, DVec3::new(0.5, 6.0, 0.5), DVec3::ZERO, 0.5, &mut e.rng);
        e.items.push(item);
        e.tnt.push(tnt::PrimedTnt::new(DVec3::new(-2.5, 6.0, -2.5), DVec3::ZERO, 4.0));
        let ctx = Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            players: vec![Target::new(PlayerId::HOST, DVec3::new(3.5, 3.0, 3.5), false)],
            daylight: 1.0,
            spawning: false,
            raining: false,
            dimension: crate::world::terrain::Dimension::Overworld,
        };
        let (mut sounds, mut splash_events, mut bubbles, mut drops) = (Vec::new(), 0, 0, 0);
        for _ in 0..50 {
            for ev in e.update(0.05, &w, &ctx) {
                if let EntityEvent::Sound { sound: MobSound::EntitySplash { ambient, volume, pitch }, .. } = ev {
                    sounds.push((ambient, volume, pitch));
                }
            }
            splash_events += e.sculk.events.iter().filter(|(_, ev, ..)| *ev == GameEvent::Splash).count();
            e.sculk.events.clear();
            for r in e.particles.drain() {
                if let crate::particles::Request::Burst(b) = r {
                    match b.kind {
                        crate::particles::Kind::Bubble => bubbles += 1,
                        crate::particles::Kind::Splash => drops += 1,
                        _ => {}
                    }
                }
            }
        }
        sounds.sort();
        assert_eq!(sounds.len(), 2, "{sounds:?}");
        assert_eq!((sounds[0].0, sounds[1].0), (false, true), "the TNT's NEUTRAL, the item's AMBIENT");
        for (_, volume, pitch) in &sounds {
            assert!((1..250).contains(volume), "a slow fall: {volume}");
            assert!((600..=1400).contains(pitch), "{pitch}");
        }
        assert_eq!(splash_events, 2);
        assert_eq!((bubbles, drops), (6 + 21, 6 + 21));
    }

    /// v1.12 Track 7: a firework rocket (`FireworkRocketEntity`, a
    /// `Projectile` 0.25 across whose `tick` takes `baseTick`) splashes as
    /// it enters water, `NEUTRAL`, with 6 bubbles and 6 splashes at the
    /// water's surface: 8/9 up the top source (26.4's `getFluidPos`), not
    /// at the top of its block.
    #[test]
    fn rockets_splash_into_water_at_its_surface() {
        use crate::particles::{Kind, Request};
        let w = pool();
        let mut e = Entities::new(5);
        let stack = crate::inventory::Stack::new(crate::content::fireworks::FIREWORK_ROCKET, 1);
        let mut r = firework::Rocket::new(DVec3::new(0.5, 3.2, 0.5), &stack, None, &mut e.rng);
        r.vel = DVec3::new(0.0, -0.5, 0.0);
        e.fireworks.push(r);
        let ctx = Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            players: Vec::new(),
            daylight: 1.0,
            spawning: false,
            raining: false,
            dimension: crate::world::terrain::Dimension::Overworld,
        };
        let mut events = Vec::new();
        e.update_fireworks(&w, &ctx, &Default::default(), &mut events);
        e.particles.drain().for_each(drop);
        e.non_mob_splashes(&w, &mut events);
        let splashes = events
            .iter()
            .filter(|ev| matches!(ev, EntityEvent::Sound { sound: MobSound::EntitySplash { ambient: false, .. }, .. }))
            .count();
        assert_eq!(splashes, 1);
        let (mut bubbles, mut tops) = (0, Vec::new());
        for r in e.particles.drain() {
            if let Request::Burst(b) = r {
                match b.kind {
                    Kind::Bubble => bubbles += 1,
                    Kind::Splash => tops.push(b.pos.y),
                    _ => {}
                }
            }
        }
        assert_eq!((bubbles, tops.len()), (6, 6));
        let surface = 2.0 + f64::from(8.0f32 / 9.0);
        assert!(tops.iter().all(|&y| y == surface), "{tops:?}");
        // Under the surface already: no second splash.
        events.clear();
        e.update_fireworks(&w, &ctx, &Default::default(), &mut events);
        e.non_mob_splashes(&w, &mut events);
        assert!(!events.iter().any(|ev| matches!(ev, EntityEvent::Sound { sound: MobSound::EntitySplash { .. }, .. })));
    }

    /// `doWaterSplashEffect`'s volume: the movement's speed (the vertical
    /// counting whole, the horizontal at a fifth) at 0.2, at most 1.
    #[test]
    fn splash_volume_is_javas_speed() {
        assert!((splash_speed(DVec3::new(0.0, -1.0, 0.0), 0.2) - 0.2).abs() < 1e-6);
        assert!((splash_speed(DVec3::new(1.0, 0.0, 0.0), 0.2) - 0.2 * 0.2f32.sqrt()).abs() < 1e-6);
        assert_eq!(splash_speed(DVec3::new(0.0, -10.0, 0.0), 0.2), 1.0);
        assert_eq!(splash_speed(DVec3::ZERO, 0.9), 0.0);
    }
}
