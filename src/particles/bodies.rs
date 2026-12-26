//! v1.14 Track 8: what entities give off as they go: the `addParticle`
//! calls of Java 26.4.1's client-side entity ticks. Each client works them
//! out from where the entity is and was, so a guest needs no word from the
//! host.

use glam::{DVec3, IVec3, Vec3Swizzles};

use super::types::random_vec;
use super::{Burst, Detail, Kind, Request, Setting, System};
use crate::entity::{Entities, Mob, MobKind, dragon::Phase};
use crate::physics::Shape;
use crate::player::{HALF_WIDTH, Player};
use crate::world::{World, block::Block};

/// `Entity.getRandomX(1)`, `getRandomY() + up` and `getRandomZ(1)`: `count`
/// particles about a body at `pos`, drifting by a gaussian 0.02 each way,
/// as entity events make hearts, sparkles and smoke.
pub fn about_body(kind: Kind, pos: DVec3, shape: Shape, count: u16, up: f64) -> Request {
    let mut b = Burst::new(kind, pos + DVec3::Y * (shape.height * 0.5 + up), count);
    b.spread = DVec3::new(shape.half_width * 2.0, shape.height * 0.5, shape.half_width * 2.0);
    b.velocity_spread = DVec3::splat(0.02);
    Request::Burst(b)
}

/// The still `HAPPY_VILLAGER` over a young animal that food makes older:
/// `getRandomX(1)`, `getRandomY() + 0.5`, `getRandomZ(1)`.
pub fn sparkle(pos: DVec3, shape: Shape) -> Request {
    let Request::Burst(mut b) = about_body(Kind::HappyVillager, pos, shape, 1, 0.5) else { unreachable!() };
    b.velocity_spread = DVec3::ZERO;
    Request::Burst(b)
}

/// `Entity.spawnSprintParticle`: a crumb of the block in `cell`
/// (`getOnPosLegacy`: 0.2 below the feet), which holds up something at `pos`
/// that is `width` wide, kicked up behind it as it moves at `movement` a
/// tick; `dice` its two draws.
pub fn sprint_dust(
    world: &World,
    cell: IVec3,
    pos: DVec3,
    width: f64,
    movement: DVec3,
    dice: [f64; 2],
) -> Option<Request> {
    let block = world
        .get_block(cell)
        .filter(|&b| b != Block::AIR && !b.is_fluid() && b.kind() != crate::world::block::RenderKind::Undrawn)?;
    // From the block's own top where the feet are past its side.
    let along = |at: f64, die: f64, side: i32| {
        let at = (at.floor() as i32, at + (die - 0.5) * width);
        if at.0 == side { at.1 } else { at.1.clamp(f64::from(side), f64::from(side) + 1.0) }
    };
    let (x, z) = (along(pos.x, dice[0], cell.x), along(pos.z, dice[1], cell.z));
    let vel = DVec3::new(movement.x * -4.0, 1.5, movement.z * -4.0);
    Some(Request::Sprint { pos: DVec3::new(x, pos.y + 0.1, z), vel, cell, block })
}

/// `LivingEntity.checkFallDamage`: the dust of the `block` under `feet`
/// thrown up where something fell with `power` (`calculateFallPower`: the
/// distance over what it falls safely).
pub fn landing_dust(block: Option<Block>, feet: DVec3, power: f64) -> Option<Request> {
    let power = power.floor();
    if power <= 0.0 {
        return None;
    }
    let block =
        block.filter(|&b| b != Block::AIR && !b.is_fluid() && b.kind() != crate::world::block::RenderKind::Undrawn)?;
    let scale = (f64::from(0.2f32) + power / 15.0).min(2.5);
    Some(Request::Blocks { pos: feet, block, count: (150.0 * scale) as u16, spread: DVec3::ZERO, speed: 0.15 })
}

/// What a player's landing `fallen` blocks down kicks up, from the block
/// that holds them: [`landing_dust`], and more after a mace's smash
/// (`ServerPlayer.checkFallDamage`'s `spawnExtraParticlesOnFall`).
pub fn player_landing(player: &mut Player, fallen: f64, power: f64, world: &mut World) {
    if fallen <= 0.0 || player.vehicle.is_some() {
        return;
    }
    let below = player.on_pos(&*world, 0.2);
    let block = world.get_block(below);
    if std::mem::take(&mut player.smash_dust)
        && let Some(block) = block
    {
        world.particles.push(Request::Blocks {
            pos: below.as_dvec3() + DVec3::new(0.5, 1.0, 0.5),
            block,
            count: (50.0 * fallen).clamp(0.0, 200.0) as u16,
            spread: DVec3::splat(0.3),
            speed: 0.15,
        });
    }
    // Where the block is beside the feet, from its edge.
    let mut feet = player.pos;
    if below.xz() != feet.floor().as_ivec3().xz() {
        let middle = below.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        let off = feet - middle;
        let most = off.x.abs().max(off.z.abs());
        feet = (middle + off / most * 0.5).with_y(feet.y);
    }
    if let Some(dust) = landing_dust(block, feet, power) {
        world.particles.push(dust);
    }
}

/// `Player.damageStatsAndHearts`: a dark heart for every two points a
/// player's blow over 2 took, from the `middle` of what it hit.
pub fn damage_hearts(middle: DVec3, dealt: f32) -> Option<Request> {
    let spread = DVec3::new(0.1, 0.0, 0.1);
    (dealt > 2.0).then(|| Request::Burst(Burst::sent(Kind::DamageIndicator, middle, (dealt * 0.5) as u16, spread, 0.2)))
}

impl System {
    /// The trails and motes of `entities` within 32 blocks of `centers`, or
    /// 128 for the types seen from there.
    pub(super) fn bodies(&mut self, world: &World, entities: &Entities, centers: &[DVec3], setting: Setting) {
        let within = |pos: DVec3, range: f64| centers.iter().any(|c| pos.distance_squared(*c) <= range * range);
        let near = |pos: DVec3| within(pos, 32.0);
        // Only dragons' breath, explosions and glow squid show on Minimal.
        self.dragons(entities, &near, setting);
        self.potion_clouds(entities, &near, setting);
        // `GlowSquid.aiStep`: `getRandomX(0.6)`.
        let squid = |m: &&Mob| m.kind == MobKind::GlowSquid && m.alive() && within(m.pos, 128.0);
        for m in entities.mobs.iter().filter(squid) {
            let shape = m.shape();
            let r = random_vec(&mut self.rng) * 2.0 - DVec3::new(1.0, 0.0, 1.0);
            let reach = shape.half_width * 2.0 * 0.6;
            self.add(Kind::Glow, m.pos + r * DVec3::new(reach, shape.height * 0.5, reach), DVec3::ZERO, setting);
        }
        if setting == Setting::Minimal {
            return;
        }
        for mob in entities.mobs.iter().filter(|m| near(m.pos) && m.alive()) {
            self.mob_motes(world, mob, setting);
        }
        // `PrimedTnt.tick`.
        for t in entities.tnt.iter().filter(|t| near(t.pos)) {
            self.add(Kind::Smoke, t.pos + DVec3::Y * 0.5, DVec3::ZERO, setting);
        }
        self.arrows(world, entities, &near, setting);
        // `AbstractHurtingProjectile.createParticleTrail`: fireballs and
        // skulls smoke, a dragon's fireball breathes, wind charges don't.
        let smoking = entities.fireballs.iter().map(|f| (f.pos, f.previous_pos, Kind::Smoke));
        let skulls = entities.wither_skulls.iter().map(|k| (k.pos, k.previous_pos, Kind::Smoke));
        let fight = entities.fight.iter().flat_map(|f| f.fireballs.iter());
        let breathing =
            fight.chain(&entities.wild_dragons.fireballs).map(|f| (f.pos, f.previous_pos, Kind::DragonBreath));
        for (pos, previous, kind) in smoking.chain(skulls).chain(breathing).filter(|(pos, ..)| near(*pos)) {
            self.wake(world, pos, previous, setting);
            self.add(kind, pos + DVec3::Y * 0.5, DVec3::ZERO, setting);
        }
        // `ThrowableProjectile.applyInertia` and tridents (`AbstractArrow`).
        let thrown = entities.thrown.iter().map(|t| (t.pos, t.previous_pos));
        let pearls = entities.pearls.iter().map(|p| (p.pos, p.previous_pos));
        let potions = entities.potions.iter().map(|p| (p.pos, p.previous_pos));
        let tridents = entities.tridents.iter().filter(|t| !t.in_ground).map(|t| (t.pos, t.previous_pos));
        for (pos, previous) in thrown.chain(pearls).chain(potions).chain(tridents).filter(|(pos, _)| near(*pos)) {
            self.wake(world, pos, previous, setting);
        }
    }

    /// `Projectile.addBubbleParticles`: four bubbles just behind a
    /// projectile in water, moving with it.
    fn wake(&mut self, world: &World, pos: DVec3, previous: DVec3, setting: Setting) {
        let movement = pos - previous;
        if movement != DVec3::ZERO && in_water(world, previous) {
            let mut bubbles = Burst::one(Kind::Bubble, previous - movement * 0.25, movement);
            bubbles.count = 4;
            self.burst(bubbles, setting);
        }
    }

    fn arrows(&mut self, world: &World, entities: &Entities, near: &impl Fn(DVec3) -> bool, setting: Setting) {
        for a in entities.arrows.iter().filter(|a| near(a.pos)) {
            let movement = a.pos - a.previous_pos;
            // A guest's copy only shows it by not moving.
            let stuck = a.is_stuck() || movement == DVec3::ZERO;
            if !stuck {
                self.wake(world, a.pos, a.previous_pos, setting);
                // `AbstractArrow.tick`: a critical one's sparks along the way
                // it moved this tick, thrown back.
                if a.critical {
                    for i in 0..4 {
                        let at = a.previous_pos + movement * (f64::from(i) / 4.0);
                        self.add(Kind::Crit, at, -movement + DVec3::Y * 0.2, setting);
                    }
                }
                // `SpectralArrow.tick`.
                if a.spectral {
                    self.add(Kind::Effect, a.pos, DVec3::ZERO, setting);
                }
            }
            // `Arrow.makeParticle`: two a tick in the potion's colour in
            // flight, then one every five.
            if let Some(color) = a.tip_colour().filter(|_| !a.spectral) {
                let count = if stuck { u32::from(self.game_time.is_multiple_of(5)) } else { 2 };
                for _ in 0..count {
                    // `getRandomX(0.5)` of a box half a block each way.
                    let offset = random_vec(&mut self.rng) - DVec3::new(0.5, 0.0, 0.5);
                    let mote = Burst::new(Kind::Effect, a.pos + offset * 0.5, 1).tinted(rgb(color));
                    self.burst(mote, setting);
                }
            }
        }
    }

    /// `AreaEffectCloud.clientTick` of a lingering potion: over its first
    /// ten ticks two motes at its middle half the time, one in two of them
    /// white, then as many as its area in blocks, all in the colour of its
    /// contents.
    fn potion_clouds(&mut self, entities: &Entities, near: &impl Fn(DVec3) -> bool, setting: Setting) {
        for cloud in entities.clouds.iter().filter(|c| near(c.pos)) {
            let waiting = cloud.age < cloud.wait_time;
            if waiting && self.rng.chance(0.5) {
                continue;
            }
            let (count, radius) = if waiting {
                (2, 0.2)
            } else {
                ((std::f32::consts::PI * cloud.radius * cloud.radius).ceil() as u32, f64::from(cloud.radius))
            };
            for _ in 0..count.min(256) {
                let (sin, cos) = (self.unit() * std::f64::consts::TAU).sin_cos();
                let distance = self.unit().sqrt() * radius;
                let white = waiting && self.rng.chance(0.5);
                let color = if white { [1.0; 4] } else { rgb(cloud.colour()) };
                let at = cloud.pos + DVec3::new(cos * distance, 0.0, sin * distance);
                let mut mote = Burst::new(Kind::Effect, at, 1).tinted(color);
                mote.important = true;
                self.burst(mote, setting);
            }
        }
    }

    /// `EnderDragon.aiStep` and `tickDeath` and the phases' `doClientTick`:
    /// the explosions round a dying dragon, and the breath of one landing
    /// or perched.
    fn dragons(&mut self, entities: &Entities, near: &impl Fn(DVec3) -> bool, setting: Setting) {
        let fight = entities.fight.iter().filter_map(|f| f.dragon.as_ref().map(|d| (d, Some(f.podium))));
        let wild = entities.wild_dragons.dragons.iter().map(|w| (&w.dragon, None));
        let mut flaming = false;
        for (d, podium) in fight.chain(wild) {
            // Its explosions are seen from any distance: great ones now and
            // then as it flies back beaten and as it goes at last
            // (`DragonDeathPhase.doClientTick`, `tickDeath`), and one a tick
            // in between.
            let dying = d.death_ticks > 0;
            if dying || d.phase == Phase::Dying {
                let mut round = || (random_vec(&mut self.rng) - DVec3::splat(0.5)) * DVec3::new(8.0, 4.0, 8.0);
                let (one, big) = (round(), round());
                let centre = d.pos + DVec3::Y * 2.0;
                if dying {
                    self.burst(Burst::new(Kind::Explosion, centre + one, 1), setting);
                }
                if if dying { (180..=200).contains(&d.death_ticks) } else { self.game_time.is_multiple_of(10) } {
                    self.explosion(centre + big);
                }
                continue;
            }
            let ticks = self.flame_ticks + 1;
            // `getHeadLookVector`: nose down as it nears the egg, half up
            // where it sits (Java's look runs out of the dragon's back).
            let (pitch, mouthfuls, fall, share) = match d.phase {
                Phase::Landing => {
                    let egg = podium.map_or(d.pos, |p| p.as_dvec3() + DVec3::splat(0.5));
                    (-45.0 / (egg.distance(d.pos) / 4.0).max(1.0), 1, 0.3, 1.0)
                }
                Phase::SittingFlaming => {
                    flaming = true;
                    if ticks >= 10 || !ticks.is_multiple_of(2) {
                        continue;
                    }
                    (-45.0, 6, 0.6, 0.0)
                }
                _ => continue,
            };
            if !near(d.pos) {
                continue;
            }
            let look = d.look(pitch as f32);
            let movement = (d.pos - d.previous_pos) * share;
            for _ in 0..8 {
                let at = d.head() + self.nudge(0.5);
                for step in 0..mouthfuls {
                    let along = if mouthfuls == 1 { 1.0 } else { f64::from(step) };
                    let vel = look * DVec3::new(-0.08 * along, -fall, -0.08 * along) + movement;
                    self.burst(Burst::one(Kind::DragonBreath, at, vel).with(Detail::Power(1.0)), setting);
                }
            }
        }
        self.flame_ticks = if flaming { self.flame_ticks.saturating_add(1) } else { 0 };
    }

    /// `WitherBoss.aiStep`: smoke at each head, its armour's motes and the
    /// swirl of its charge.
    fn wither(&mut self, m: &Mob, setting: Setting) {
        use crate::entity::wither::{head_pos, powered};
        for head in 0..3 {
            let head = head_pos(m.pos, m.yrot(), head);
            let at = head + self.nudge(0.3);
            self.add(Kind::Smoke, at, DVec3::ZERO, setting);
            if powered(m) && self.rng.next_int(4) == 0 {
                let at = head + self.nudge(0.3);
                self.burst(Burst::new(Kind::Effect, at, 1).tinted([0.7, 0.7, 0.5, 1.0]), setting);
            }
        }
        if m.wither.as_ref().is_some_and(|s| s.invul > 0) {
            for _ in 0..3 {
                let at = m.pos + self.nudge(1.0).with_y(self.unit() * 3.3);
                self.burst(Burst::new(Kind::Effect, at, 1).tinted([0.7, 0.7, 0.9, 1.0]), setting);
            }
        }
    }

    /// What a player gives off going at `movement` a tick: what [`wading`]
    /// throws up and `Entity.baseTick`'s sprint particle. Every client makes
    /// everyone's, so none is sent.
    ///
    /// [`wading`]: System::wading
    pub fn player_motes(&mut self, world: &World, player: &Player, movement: DVec3, setting: Setting) {
        self.wading(world, player.pos, player.collision_shape().height, movement, setting);
        let wet = |b: Block| b.holds_water() || b.is_lava();
        // `LocalPlayer.canSpawnSprintParticle`, and `RemotePlayer`'s.
        if !player.sprinting
            || player.flying
            || player.crouching
            || player.vehicle.is_some()
            || world.get_block(player.pos.floor().as_ivec3()).is_none_or(wet)
        {
            return;
        }
        let dice = [self.unit(), self.unit()];
        let under = player.on_pos(world, 0.2);
        if let Some(dust) = sprint_dust(world, under, player.pos, HALF_WIDTH * 2.0, movement, dice) {
            self.request(dust, setting, world);
        }
    }

    /// `RedStoneOreBlock.stepOn`: dust round the ore under a player of this
    /// screen, as Java shows only their own.
    pub fn stepping(&mut self, world: &World, player: &Player, setting: Setting) {
        if player.on_ground && !player.crouching {
            let below = player.on_pos(world, 0.2);
            let base = world.get_block(below).map(Block::base);
            if matches!(base, Some(Block::REDSTONE_ORE | Block::DEEPSLATE_REDSTONE_ORE)) {
                self.ore(world, below, setting);
            }
        }
    }

    /// Flakes from powder snow a living body wades through
    /// (`PowderSnowBlock.entityInside`), and the spray where a bubble column
    /// it is in breaks the surface (`Entity.sendBubbleColumnParticles`).
    fn wading(&mut self, world: &World, pos: DVec3, height: f64, movement: DVec3, setting: Setting) {
        use crate::world::{bubble::is_column, scaffolding::POWDER_SNOW};
        let feet = pos.floor().as_ivec3();
        let snow = match world.get_block(feet) {
            Some(b) if b == POWDER_SNOW => true,
            Some(b) if b.holds_water() || is_column(b) => false,
            _ => return,
        };
        // The tallest mob is under four blocks.
        for y in feet.y..=((pos.y + height).floor() as i32).min(feet.y + 4) {
            let cell = feet.with_y(y);
            let Some(b) = world.get_block(cell) else { return };
            if snow {
                if b == POWDER_SNOW && movement.with_y(0.0) != DVec3::ZERO && self.rng.chance(0.5) {
                    let mut aside = || (self.unit() * 2.0 - 1.0) / 12.0;
                    let vel = DVec3::new(aside(), 0.05, aside());
                    self.add(Kind::Snowflake, pos.with_y(f64::from(y) + 1.0), vel, setting);
                }
            } else if is_column(b) && world.get_block(cell + IVec3::Y) == Some(Block::AIR) {
                for _ in 0..2 {
                    for (kind, dist, speed) in [(Kind::Splash, 0.0, 1.0), (Kind::Bubble, 0.01, 0.2)] {
                        let at = cell.as_dvec3() + DVec3::new(self.unit(), 1.0, self.unit());
                        self.burst(Burst::sent(kind, at, 1, DVec3::Y * dist, speed), setting);
                    }
                }
            }
        }
    }

    /// `count` crumbs of `block` at `pos`, with no motion of their own.
    fn crumbs(&mut self, pos: DVec3, block: Block, count: u32, setting: Setting) {
        if block == Block::AIR || block.is_fluid() {
            return;
        }
        for _ in 0..count {
            if self.accept(setting, false, false) {
                let p = self.terrain(pos, pos.floor(), block, DVec3::ZERO);
                self.pool.spawn(p);
            }
        }
    }

    /// [`sprint_dust`] behind a mob.
    fn kick(&mut self, world: &World, m: &Mob, movement: DVec3, setting: Setting) {
        let under = (m.pos - DVec3::Y * 0.2).floor().as_ivec3();
        let dice = [self.unit(), self.unit()];
        if let Some(dust) = sprint_dust(world, under, m.pos, m.shape().half_width * 2.0, movement, dice) {
            self.request(dust, setting, world);
        }
    }

    /// `Breeze.jumpTrailStartedTick`: how many ticks breeze `uid` has been in
    /// the air, this one with them.
    fn leaping(&mut self, uid: u32) -> u8 {
        match self.leaps.iter_mut().find(|l| l.0 == uid) {
            Some(leap) => {
                leap.1 = leap.1.saturating_add(1);
                leap.1
            }
            None => {
                // One gone in mid-leap is never landed.
                if self.leaps.len() >= 64 {
                    self.leaps.remove(0);
                }
                self.leaps.push((uid, 1));
                1
            }
        }
    }

    /// The client tick of one mob.
    fn mob_motes(&mut self, world: &World, m: &Mob, setting: Setting) {
        let shape = m.shape();
        let (width, height) = (shape.half_width * 2.0, shape.height);
        // `getViewVector`, and `yRot`'s cosine and sine as Java has them.
        let (sin, cos) = f64::from(m.yaw).sin_cos();
        let ahead = DVec3::new(cos, 0.0, sin);
        let aside = DVec3::new(sin, 0.0, -cos);
        let movement = m.pos - m.previous_pos;
        self.wading(world, m.pos, height, movement, setting);
        // `getInBlockState`, or `getBlockStateOn` where that is air.
        let ground = || {
            let at = |down: f64| world.get_block((m.pos - DVec3::Y * down).floor().as_ivec3());
            at(0.0).filter(|&b| b != Block::AIR).or_else(|| at(1.0e-5)).unwrap_or(Block::AIR)
        };
        match m.kind {
            // `Phantom.tick`: from both wing tips, up and down with them.
            MobKind::Phantom => {
                let ticks = f64::from((m.uid % 4096) * 3 + m.tick_count % 4096);
                let beat = ((ticks * 7.448_451f64).to_radians() + std::f64::consts::PI).cos();
                let up = DVec3::Y * (0.3 + beat * 0.45) * height * 2.5;
                for side in [1.0, -1.0] {
                    self.add(Kind::Mycelium, m.pos + up + aside * width * 1.48 * side, DVec3::ZERO, setting);
                }
            }
            // `Guardian.aiStep`: a wake as it swims and bubbles along its
            // beam.
            MobKind::Guardian | MobKind::ElderGuardian => {
                if movement.length_squared() > 1.0e-4 && in_water(world, m.pos) {
                    for _ in 0..2 {
                        let r = random_vec(&mut self.rng) - DVec3::new(0.5, 0.0, 0.5);
                        let at = m.pos + r * DVec3::new(width, height, width) - ahead * 1.5;
                        self.add(Kind::Bubble, at, DVec3::ZERO, setting);
                    }
                }
                if let (Some(scale), Some((from, to))) = (m.guardian_beam_scale(), m.guardian_beam()) {
                    let (scale, way) = (f64::from(scale), to - from);
                    let (length, mut along) = (way.length(), self.unit());
                    // At most two dozen: a beam is 15 blocks long and the
                    // steps never under 0.8.
                    for _ in 0..24 {
                        if along >= length {
                            break;
                        }
                        along += 1.8 - scale + self.unit() * (1.7 - scale);
                        self.add(Kind::Bubble, from + way / length * along, DVec3::ZERO, setting);
                    }
                }
            }
            // `Dolphin.tick`: a dolphin at speed.
            MobKind::Dolphin => {
                if movement.length_squared() > 0.03 && in_water(world, m.pos) {
                    let back = 1.2 - self.unit() * 0.7;
                    for side in [0.3, -0.3, 0.3, -0.3] {
                        self.add(Kind::Dolphin, m.pos - ahead * back + aside * side, DVec3::ZERO, setting);
                    }
                }
            }
            // `AbstractNautilus.spawnBubbles`: from its mouth, more as it
            // goes faster.
            MobKind::Nautilus | MobKind::ZombieNautilus => {
                let speed = movement.length();
                if in_water(world, m.pos) && self.unit() < (speed * 2.0).clamp(0.15, 1.0) {
                    let spread = self.unit() * 0.8 * (1.0 + speed);
                    let vel = (random_vec(&mut self.rng) - DVec3::splat(0.5)) * spread;
                    self.add(Kind::Bubble, m.pos + DVec3::Y * 0.25 - ahead * 1.1, vel, setting);
                }
            }
            // `IronGolem.canSpawnSprintParticle`: one step in five.
            MobKind::IronGolem if movement.with_y(0.0).length_squared() > 2.5e-7 && self.rng.next_int(5) == 0 => {
                self.kick(world, m, movement, setting);
            }
            // `Entity.canSpawnSprintParticle`: the only mobs that ever
            // sprint, besides a hopping rabbit.
            MobKind::Cat | MobKind::Ocelot if m.feline_pose() == (false, true) => {
                let wet = |b: Block| b.holds_water() || b.is_lava();
                if !world.get_block(m.pos.floor().as_ivec3()).is_none_or(wet) {
                    self.kick(world, m, movement, setting);
                }
            }
            // `Witch.handleEntityEvent(15)`, which `aiStep` sends one tick in
            // 1,333: the count's limit is drawn anew each time round.
            MobKind::Witch if self.rng.next_f32() < 7.5e-4 => {
                let top = m.pos + DVec3::Y * (height + 0.5);
                let mut made = 0;
                while made < self.rng.next_int(35) + 10 {
                    let at = top + self.nudge(0.13);
                    self.add(Kind::Witch, at, DVec3::ZERO, setting);
                    made += 1;
                }
            }
            MobKind::Wither => self.wither(m, setting),
            // `Breeze.tick`: a crumb of the ground at its foot, twenty as it
            // slides and three over the first five ticks of a leap.
            MobKind::Breeze => {
                use crate::entity::breeze::Pose;
                let pose = m.breeze.as_ref().map_or(Pose::Standing, |s| s.pose);
                match pose {
                    Pose::Sliding => self.crumbs(m.pos, ground(), 20, setting),
                    Pose::LongJumping if self.leaping(m.uid) > 5 => {}
                    Pose::LongJumping => self.crumbs(m.pos + movement + DVec3::Y * 0.1, ground(), 3, setting),
                    _ => {
                        self.leaps.retain(|l| l.0 != m.uid);
                        self.crumbs(m.pos, ground(), 1, setting);
                    }
                }
            }
            // `Warden.clientDiggingParticles`: over the first four and a half
            // seconds of digging in or out.
            MobKind::Warden => {
                let digging = m.warden.as_ref().filter(|s| s.digging_or_emerging());
                if digging.and_then(|s| s.action).is_some_and(|(_, ticks)| ticks < 90) {
                    let on = world.get_block((m.pos - DVec3::Y * 1.0e-5).floor().as_ivec3()).unwrap_or(Block::AIR);
                    for _ in 0..30 {
                        let mut aside = || self.unit() * 1.4 - 0.7;
                        let at = m.pos + DVec3::new(aside(), 0.0, aside());
                        self.crumbs(at, on, 1, setting);
                    }
                }
            }
            _ => {}
        }
        // `SpellcasterIllager.tick`: motes in the spell's colour at both
        // hands, which wave; and `Ravager.stunEffect`.
        let Some(s) = &m.illager else { return };
        if s.casting_spell() {
            let wave = (f64::from(m.tick_count) * 0.6662).cos() * 0.25;
            let (sin, cos) = (f64::from(m.body_yaw) - std::f64::consts::FRAC_PI_2 + wave).sin_cos();
            let [r, g, b] = s.spell.colour();
            for side in [0.6, -0.6] {
                let hand = m.pos + DVec3::new(cos * side, 1.8, sin * side);
                self.burst(Burst::new(Kind::Effect, hand, 1).tinted([r, g, b, 1.0]), setting);
            }
        }
        if s.stun_tick > 0 && self.rng.next_int(6) == 0 {
            let (sin, cos) = f64::from(m.body_yaw).sin_cos();
            let mut about = || self.unit() * 0.6 - 0.3;
            let (x, z) = (about(), about());
            let at = m.pos + DVec3::new(cos * width + x, height - 0.3, sin * width + z);
            self.burst(Burst::new(Kind::Effect, at, 1).tinted([0.498, 0.514, 0.573, 1.0]), setting);
        }
    }
}

fn rgb(color: [u8; 3]) -> [f32; 4] {
    let [r, g, b] = color.map(|c| f32::from(c) / 255.0);
    [r, g, b, 1.0]
}

fn in_water(world: &World, pos: DVec3) -> bool {
    world.get_block(pos.floor().as_ivec3()).is_some_and(Block::holds_water)
}
