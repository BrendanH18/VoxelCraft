//! A fishing bobber. It flies like Java's hook (about 1.1 blocks a tick,
//! 0.03 gravity, 0.92 drag), bobs in water, and bites after 100–600 ticks
//! minus 100 per Lure level. Rain can shorten that wait; a roof can stretch
//! it. Reeling during the bite rolls Java 26.3's `gameplay/fishing` loot
//! table ([`crate::content::fishing`]): junk, fish, and treasure in open water.
//!
//! The hook bobs on Java's per-tick spring against the fluid surface and snags
//! the first mob it touches, which reeling drags toward the player.
//! Luck and the jungle biome are read when the line is reeled, as in Java.

use crate::world::loot::Random;
use glam::{DVec3, IVec3};

use super::loot_context::EntityEnv;
use super::mob_index::MobIndex;
use super::{Ctx, Mob, MobWorld, PlayerId, Rng};
use crate::content::fishing::{self, Condition, Entry, Loot};
use crate::inventory::Stack;
use crate::particles::{Burst, Kind};
use crate::physics::{self, CollisionContext, Shape};
use crate::world::block::Block;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Flying,
    Bobbing,
    /// Snagged on a mob (Java's `HOOKED_IN_ENTITY`).
    Hooked,
}

#[derive(Clone, Copy, Debug)]
pub struct Bobber {
    pub owner: PlayerId,
    pub pos: DVec3,
    pub previous_pos: DVec3,
    pub(super) vel: DVec3,
    state: State,
    on_ground: bool,
    ground_ticks: u16,
    /// Fractional game ticks left over from the last update.
    tick_acc: f32,
    /// R16b: a fish bit since the last update (`FISHING_BOBBER_SPLASH`).
    pub(super) splashed: bool,
    /// v1.14 Track 8: what shows on the water of a fish this tick, and the
    /// way it swims in (`fishAngle`, degrees). Not saved.
    pub(super) sign: Option<Sign>,
    fish_angle: f32,
    time_until_lured: i32,
    time_until_hooked: i32,
    nibble: i32,
    pub biting: bool,
    open_water: bool,
    out_of_water: i32,
    lure: i32,
    luck: i32,
    /// The `uid` of the mob the hook is snagged on.
    hooked: Option<u32>,
    /// v1.0 gap Track 4c: the End crystal or dragon part it is snagged on
    /// (`EnderDragonPart` and `EndCrystal` are pickable).
    hooked_boss: Option<super::dragon::Hit>,
    /// v1.0 gap Track 8d: `remainingFireTicks` (it applies block effects,
    /// `FishingHook.tick`), and the block its flight hit this tick, for
    /// `onHitBlock`'s `onProjectileHit`. Not saved.
    fire: u16,
    pub(super) struck: Option<glam::IVec3>,
}

/// v1.14 Track 8: `FishingHook.catchingFish`'s particles for one tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Sign {
    /// A fish swims in along (`sin`, `cos`), with a bubble now and then.
    Wake {
        at: DVec3,
        sin: f64,
        cos: f64,
        bubble: bool,
    },
    /// Something stirs a few blocks off.
    Tease {
        at: DVec3,
        count: u16,
    },
    Bite,
}

impl Sign {
    /// Its particles, `hook` where the hook is.
    pub(super) fn particles(self, hook: DVec3) -> [Option<Burst>; 3] {
        /// `EntityTypes.FISHING_BOBBER`'s width.
        const WIDTH: f64 = 0.25;
        match self {
            Sign::Wake { at, sin, cos, bubble } => {
                let side = DVec3::new(cos * 0.04, 0.01, sin * -0.04);
                let spread = DVec3::new(sin, 0.1, cos);
                [
                    bubble.then(|| Burst::sent(Kind::Bubble, at - DVec3::Y * 0.1, 1, spread, 0.0)),
                    Some(Burst::one(Kind::Fishing, at, side)),
                    Some(Burst::one(Kind::Fishing, at, side * DVec3::new(-1.0, 1.0, -1.0))),
                ]
            }
            Sign::Tease { at, count } => {
                [Some(Burst::sent(Kind::Splash, at, count, DVec3::new(0.1, 0.0, 0.1), 0.0)), None, None]
            }
            Sign::Bite => {
                let burst = |kind| {
                    let count = (1.0 + WIDTH * 20.0) as u16;
                    Some(Burst::sent(kind, hook + DVec3::Y * 0.5, count, DVec3::new(WIDTH, 0.0, WIDTH), 0.2))
                };
                [burst(Kind::Bubble), burst(Kind::Fishing), None]
            }
        }
    }
}

/// Whether the cell under `at`, on the water, holds still water
/// (`Fluids.WATER`).
fn wet<W: MobWorld + ?Sized>(world: &W, at: DVec3) -> bool {
    world.block((at - DVec3::Y).floor().as_ivec3()).is_some_and(crate::world::potent_sulfur::water_source)
}

/// What reeling a bobber does to the rod and what it brings back.
pub struct Retrieve {
    pub wear: u16,
    pub catch: Option<Stack>,
    /// v1.7 Track 2: the rest of a data pack fishing table's roll, which
    /// may give more than one stack.
    pub more: Vec<Stack>,
    pub xp: u32,
}

impl Bobber {
    /// A LAN client's copy: drawn only, never simulated.
    pub(super) fn replica(owner: PlayerId, pos: DVec3, previous_pos: DVec3, biting: bool) -> Self {
        let mut b = Self::cast(owner, pos, DVec3::X, 0, 0, &mut Rng::new(0));
        b.pos = pos;
        b.previous_pos = previous_pos;
        b.biting = biting;
        b
    }

    /// Cast from `eye` along `dir`. `lure` and `luck` are the rod's levels.
    pub fn cast(owner: PlayerId, eye: DVec3, dir: DVec3, lure: u8, luck: u8, rng: &mut Rng) -> Self {
        let dir = dir.normalize_or(DVec3::NEG_Z);
        let mut scale = || 0.6 + triangle(rng, 0.5, 0.0103365);
        let vel = DVec3::new(dir.x * scale(), dir.y * scale(), dir.z * scale()) * 20.0;
        Self {
            owner,
            pos: eye,
            previous_pos: eye,
            vel,
            state: State::Flying,
            on_ground: false,
            ground_ticks: 0,
            tick_acc: 0.0,
            splashed: false,
            sign: None,
            fish_angle: 0.0,
            time_until_lured: 0,
            time_until_hooked: 0,
            nibble: 0,
            biting: false,
            open_water: true,
            out_of_water: 0,
            lure: i32::from(lure),
            luck: i32::from(luck),
            hooked: None,
            hooked_boss: None,
            fire: 0,
            struck: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn update<W: MobWorld + ?Sized>(
        &mut self,
        dt: f64,
        world: &W,
        rng: &mut Rng,
        ctx: &Ctx,
        mobs: &[Mob],
        index: &MobIndex,
        boss: &super::dragon::Boxes,
    ) -> bool {
        let owner = ctx.players.iter().find(|p| p.id == self.owner && p.alive);
        if owner.is_none_or(|p| p.pos.distance_squared(self.pos) > 1024.0)
            || crate::physics::below_world(world, self.pos)
        {
            return false;
        }
        self.tick_acc += dt as f32 * 20.0;
        let steps = (self.tick_acc as u32).min(40);
        self.tick_acc -= steps as f32;
        for _ in 0..steps {
            // FishingHook.tick counts consecutive ticks on the ground.
            self.ground_ticks = if self.on_ground { self.ground_ticks + 1 } else { 0 };
            if self.ground_ticks >= 1200 {
                return false;
            }
            let start = self.pos;
            match self.state {
                State::Flying => self.fly(world, mobs, index, boss),
                State::Bobbing => self.bob(world, rng),
                State::Hooked => self.follow(mobs, boss),
            }
            self.block_effects(world, start);
        }
        true
    }

    fn block_effects<W: MobWorld + ?Sized>(&mut self, world: &W, start: DVec3) {
        // v1.0 gap Track 8d: `applyEffectsFromBlocks` after the move, then
        // `baseTick`'s burn.
        super::projectile::tick_fire(&mut self.fire, world, start, self.pos, 0.125, 0.25);
        // v1.0 R15b (ENV-01a): `Projectile`'s bubble column pushes, unless
        // it hangs from a mob.
        if !matches!(self.state, State::Hooked)
            && let Some(dy) =
                super::projectile::bubble_columns(world, start, self.pos, 0.125, 0.25, self.vel.y / 20.0, false)
        {
            self.vel.y = dy * 20.0;
        }
        // v1.2 Track 4 (PLY-02c): and honey's side.
        if !matches!(self.state, State::Hooked)
            && let Some(slide) = super::projectile::honey(world, self.pos, 0.125, 0.25, self.vel / 20.0)
        {
            self.vel = slide * 20.0;
        }
    }

    /// v1.0 gap Track 8d: on fire (`isOnFire`).
    pub fn burning(&self) -> bool {
        self.fire > 0
    }

    /// v1.0 gap Track 8d: a LAN client's copy burns as the host says.
    pub fn set_burning(&mut self, burning: bool) {
        self.fire = if burning { self.fire.max(1) } else { 0 };
    }

    fn fly<W: MobWorld + ?Sized>(&mut self, world: &W, mobs: &[Mob], index: &MobIndex, boss: &super::dragon::Boxes) {
        let was_grounded = std::mem::take(&mut self.on_ground);
        if world.block(self.pos.floor().as_ivec3()).is_some_and(|b| b.holds_water()) {
            self.vel *= DVec3::new(0.3, 0.2, 0.3);
            self.state = State::Bobbing;
            return;
        }

        // FishingHook.checkCollision traces the pre-gravity motion. The
        // ray can hit a block before the hook's box actually lands on it.
        let mut motion = self.vel / 20.0;
        let block = if motion == DVec3::ZERO {
            None
        } else {
            // Border slabs and unloaded cells can stop a move but aren't
            // blocks to send a projectile hit to.
            super::trident::clip(world, self.pos, motion)
                .filter(|&(_, cell, _)| world.block(cell).is_some_and(|b| b != Block::AIR))
        };
        let reach = motion * block.map_or(1.0, |(t, ..)| t);
        let steps = ((reach.length() / 0.2).ceil() as u32).clamp(1, 32);
        for i in 1..=steps {
            let next = self.pos + reach * (f64::from(i) / f64::from(steps));
            if let Some(mob) = self.snagged(next, mobs, index) {
                self.hooked = Some(mob.uid);
                self.vel = DVec3::ZERO;
                self.state = State::Hooked;
                self.follow(mobs, boss);
                return;
            }
            if let Some(&(hit, ..)) = boss.list.iter().find(|(_, min, max)| {
                next.cmpge(*min - DVec3::splat(0.3)).all() && next.cmple(*max + DVec3::splat(0.3)).all()
            }) {
                self.hooked_boss = Some(hit);
                self.vel = DVec3::ZERO;
                self.state = State::Hooked;
                self.follow(mobs, boss);
                return;
            }
        }
        if let Some((_, cell, _)) = block {
            // HitResult.distanceTo returns squared distance.
            self.struck = Some(cell);
            motion = motion.normalize_or_zero() * reach.length_squared();
        }
        if !was_grounded {
            motion.y -= f64::from(0.03_f32);
        }
        if motion == DVec3::ZERO {
            self.vel = DVec3::ZERO;
            return;
        }

        // Entity.move on the server replaces onGround even on a zero
        // move. Only a clipped downward step counts, never a wall hit.
        let (min, max) = Shape::new(0.125, 0.25).aabb(self.pos);
        let mut boxes = Vec::new();
        let context = CollisionContext::entity(self.pos.y, 0.0, false);
        physics::colliders_context(world, min.min(min + motion), max.max(max + motion), Some(context), &mut boxes);
        let moved = physics::collide_with(&boxes, min, max, motion);
        self.pos += moved;
        self.on_ground = motion.y < 0.0 && moved.y != motion.y;
        if self.on_ground || moved.x != motion.x || moved.z != motion.z {
            motion = DVec3::ZERO;
        } else if moved.y != motion.y {
            motion.y = 0.0;
        }
        self.vel = motion * (0.92 * 20.0);
    }

    /// Java's `onHitEntity`: the first living mob whose box, widened by the
    /// 0.3 projectile margin, holds the hook.
    fn snagged<'a>(&self, at: DVec3, mobs: &'a [Mob], index: &MobIndex) -> Option<&'a Mob> {
        let mut hit: Option<usize> = None;
        index.visit(at - DVec3::Y * 2.0, 4.0, |i| {
            let m = &mobs[i];
            let (min, max) = m.aabb();
            if m.alive()
                && m.uid != 0
                && at.cmpge(min - 0.3).all()
                && at.cmple(max + 0.3).all()
                && hit.is_none_or(|j| i < j)
            {
                hit = Some(i);
            }
        });
        hit.map(|i| &mobs[i])
    }

    /// Hooked: ride the mob at 80% of its height, or fall free if it is gone.
    /// A crystal or dragon part is ridden the same way (`getY(0.8)` of its
    /// box), until it is gone.
    fn follow(&mut self, mobs: &[Mob], boss: &super::dragon::Boxes) {
        if let Some(hit) = self.hooked_boss {
            match boss.list.iter().find(|(h, ..)| *h == hit) {
                Some(&(_, min, max)) => {
                    let centre = (min + max) / 2.0;
                    self.pos = DVec3::new(centre.x, min.y + (max.y - min.y) * 0.8, centre.z);
                }
                None => {
                    self.hooked_boss = None;
                    self.state = State::Flying;
                }
            }
            return;
        }
        match self.hooked.and_then(|uid| mobs.iter().find(|m| m.uid == uid && m.alive())) {
            Some(mob) => {
                let (min, max) = mob.aabb();
                self.pos = DVec3::new(mob.pos.x, min.y + (max.y - min.y) * 0.8, mob.pos.z);
            }
            None => {
                self.hooked = None;
                self.state = State::Flying;
            }
        }
    }

    /// Java's `FishingHook.tick` while bobbing, once per game tick: a spring
    /// toward the fluid surface weighted by a random factor, 0.9 sideways drag,
    /// a dip while a fish bites, gravity out of the water and 0.92 drag. The
    /// velocity is kept in blocks a second.
    fn bob<W: MobWorld + ?Sized>(&mut self, world: &W, rng: &mut Rng) {
        let cell = self.pos.floor().as_ivec3();
        let in_water = world.block(cell).is_some_and(|b| b.holds_water());
        let mut vy = self.vel.y / 20.0;
        if in_water {
            self.out_of_water = (self.out_of_water - 1).max(0);
            let mut gap = self.pos.y + vy - f64::from(cell.y) - water_height(world, cell);
            if gap.abs() < 0.01 {
                gap += gap.signum() * 0.1;
            }
            self.vel.x *= 0.9;
            self.vel.z *= 0.9;
            vy -= gap * f64::from(rng.next_f32()) * 0.2;
            if self.biting {
                vy -= 0.1 * f64::from(rng.next_f32()) * f64::from(rng.next_f32());
            }
            let waiting = !self.biting;
            self.tick_bite(world, cell, rng);
            // v1.14 Track 19: `onSyncedDataUpdated`: a bite pulls the
            // hook under.
            if waiting && self.biting {
                vy = -0.4 * f64::from(0.6 + rng.next_f32() * 0.4);
            }
        } else {
            self.out_of_water = (self.out_of_water + 1).min(10);
            vy -= 0.03;
        }
        self.vel.y = vy * 20.0;
        self.pos += self.vel / 20.0;
        self.vel *= 0.92;
    }

    /// One Java tick of [`FishingHook.catchingFish`].
    fn tick_bite<W: MobWorld + ?Sized>(&mut self, world: &W, cell: IVec3, rng: &mut Rng) {
        let above = cell + IVec3::Y;
        let mut step = 1;
        if rng.next_f32() < 0.25 && world.rains_on(above) {
            step += 1;
        }
        if rng.next_f32() < 0.5 && !world.exposed(above) {
            step -= 1;
        }
        if self.nibble > 0 {
            self.nibble -= 1;
            if self.nibble <= 0 {
                self.time_until_lured = 0;
                self.time_until_hooked = 0;
                self.biting = false;
            }
        } else if self.time_until_hooked > 0 {
            self.time_until_hooked -= step;
            if self.time_until_hooked > 0 {
                self.fish_angle += triangle(rng, 0.0, 9.188) as f32;
                let (sin, cos) = f64::from(self.fish_angle).to_radians().sin_cos();
                let away = f64::from(self.time_until_hooked) * 0.1;
                let at = self.on_water(DVec3::new(sin, 0.0, cos) * away);
                if wet(world, at) {
                    let bubble = rng.next_f32() < 0.15;
                    self.sign = Some(Sign::Wake { at, sin, cos, bubble });
                }
            } else {
                self.sign = Some(Sign::Bite);
                self.nibble = 20 + (rng.next_f32() * 21.0) as i32;
                self.biting = true;
                self.splashed = true;
            }
        } else if self.time_until_lured > 0 {
            self.time_until_lured -= step;
            let left = self.time_until_lured as f32;
            let tease = 0.15
                + match self.time_until_lured {
                    ..20 => (20.0 - left) * 0.05,
                    20..40 => (40.0 - left) * 0.02,
                    40..60 => (60.0 - left) * 0.01,
                    _ => 0.0,
                };
            if rng.next_f32() < tease {
                let (sin, cos) = f64::from(rng.range(0.0, 360.0)).to_radians().sin_cos();
                let away = f64::from(rng.range(25.0, 60.0)) * 0.1;
                let at = self.on_water(DVec3::new(sin, 0.0, cos) * away);
                if wet(world, at) {
                    self.sign = Some(Sign::Tease { at, count: 2 + rng.next_int(2) as u16 });
                }
            }
            if self.time_until_lured <= 0 {
                self.fish_angle = rng.range(0.0, 360.0);
                self.time_until_hooked = 20 + (rng.next_f32() * 61.0) as i32;
            }
        } else {
            self.time_until_lured = 100 + (rng.next_f32() * 501.0) as i32 - self.lure * 100;
        }
        if self.nibble <= 0 && self.time_until_hooked <= 0 {
            self.open_water = true;
        } else {
            self.open_water = self.open_water && self.out_of_water < 10 && open_water(world, cell);
        }
    }

    /// `offset` from the hook, on top of the cell its float is in.
    fn on_water(&self, offset: DVec3) -> DVec3 {
        (self.pos + offset).with_y(self.pos.y.floor() + 1.0)
    }

    /// [`Bobber::retrieve_in_level`] in the Overworld with only the hook's
    /// Luck of the Sea.
    #[cfg(test)]
    pub(super) fn retrieve<R: Random>(&self, rng: &mut Rng, loot: &mut R, owner_luck: i32, jungle: bool) -> Retrieve {
        let biome = Some(if jungle { "jungle" } else { "plains" });
        let env = EntityEnv { dimension: crate::world::terrain::Dimension::Overworld, text: None, biome, level: None };
        self.retrieve_in_level(rng, loot, owner_luck, &env, None)
    }

    /// Reel in. A bite returns loot; sitting on the ground wears the rod for two.
    /// `owner_luck` is the player's Luck attribute (Java adds it to the rod's
    /// Luck of the Sea) and `env` where the hook is now: the loot table's
    /// `location_check` reads its biome at the reel.
    ///
    /// v1.0 second gap round R13: `loot` is the loot context's random, the
    /// world random sequence `minecraft:gameplay/fishing` (the table's
    /// `random_sequence`, which its nested tables share); the experience
    /// is the hook's own random (`random.nextInt(6) + 1`).
    ///
    /// `rod` is what the player reels with (`FishingHook.retrieve(rod)`): a
    /// data pack's fishing table sees that stack as the loot context's tool,
    /// with all its enchantments and components (v1.8 Track 1). `None` stands
    /// in a rod with only the hook's Luck of the Sea.
    pub(super) fn retrieve_in_level<R: Random>(
        &self,
        rng: &mut Rng,
        loot: &mut R,
        owner_luck: i32,
        env: &EntityEnv<'_>,
        rod: Option<Stack>,
    ) -> Retrieve {
        let jungle = matches!(env.biome, Some("jungle" | "sparse_jungle" | "bamboo_jungle"));
        let mut wear = 0;
        let mut catch = None;
        let mut more = Vec::new();
        let mut xp = 0;
        if self.hooked.is_some() || self.hooked_boss.is_some() {
            // Java: a snagged entity costs five uses and is pulled in (no loot;
            // a dragon part's pull is lost when the dragon places it again).
            wear = 5;
        } else if self.biting {
            wear = 1;
            let ctx = CatchContext { open_water: self.open_water, jungle };
            match self.pack_catch(loot, self.luck + owner_luck, ctx, env, rod) {
                Some(mut stacks) => {
                    catch = (!stacks.is_empty()).then(|| stacks.remove(0));
                    more = stacks;
                }
                None => catch = roll_catch(loot, self.luck + owner_luck, ctx),
            }
            xp = 1 + (rng.next_f32() * 6.0) as u32;
        }
        if self.on_ground {
            wear = 2;
        }
        Retrieve { wear, catch, more, xp }
    }

    /// v1.7 Track 2: a data pack's `gameplay/fishing` table, or the built-in
    /// one with a pack's `gameplay/fishing/fish|junk|treasure` in place of
    /// the category it names (the built-in table's `loot_table` entries),
    /// rolled as `FishingHook.retrieve` rolls it: the hook's position, the
    /// rod, the hook (`type_specific/fishing_hook`) and the luck. `None`
    /// when no pack changes fishing.
    fn pack_catch<R: Random>(
        &self,
        loot: &mut R,
        luck: i32,
        ctx: CatchContext,
        env: &EntityEnv<'_>,
        held: Option<Stack>,
    ) -> Option<Vec<Stack>> {
        use crate::datapack::game_loot as pack;
        if !pack::any_under("gameplay") {
            return None;
        }
        let a = crate::datapack::active::active()?;
        let sub = |c: fishing::Category| {
            let name = match c {
                fishing::Category::Junk => "junk",
                fishing::Category::Treasure => "treasure",
                fishing::Category::Fish => "fish",
            };
            a.game_loot.get(&format!("minecraft:gameplay/fishing/{name}"))
        };
        let whole = a.game_loot.get("minecraft:gameplay/fishing");
        let cats = [fishing::Category::Junk, fishing::Category::Treasure, fishing::Category::Fish];
        if whole.is_none() && cats.iter().all(|&c| sub(c).is_none()) {
            return None;
        }
        let hook = crate::loot_data::EntityView {
            kind: "minecraft:fishing_bobber".into(),
            // Selectors in set_lore run as the hook in its entity level.
            // A world borrowed for the biome or weather may be a proxy.
            dimension: env.dimension.id().into(),
            pos: self.pos,
            velocity: self.vel,
            fishing_hook: Some(self.open_water),
            ..Default::default()
        };
        let rod = held.unwrap_or_else(|| {
            let mut rod = Stack::new(crate::item::Item::FISHING_ROD, 1);
            rod.enchants.set(crate::enchant::Enchantment::LuckOfTheSea, self.luck.clamp(0, 255) as u8);
            rod
        });
        let roll = |over: pack::Override, loot: &mut R| {
            pack::roll(&over, env, loot, |c| {
                c.origin = Some(self.pos);
                c.tool = Some(Some(rod));
                c.this = Some(&hook);
                c.luck = luck as f32;
            })
        };
        if let Some(over) = whole {
            return Some(roll(over, loot));
        }
        let Some(category) = choose(loot, &fishing::CATEGORIES, luck, ctx).map(|e| e.value) else {
            return Some(Vec::new());
        };
        Some(match sub(category) {
            Some(over) => roll(over, loot),
            None => choose(loot, category.table(), luck, ctx).map(|e| loot_stack(loot, &e.value)).into_iter().collect(),
        })
    }

    /// The mob the hook is snagged on, which reeling drags toward the player.
    pub fn hooked_mob(&self) -> Option<u32> {
        self.hooked
    }
}

/// Java's `FluidState.getHeight`: a full block under more water, otherwise
/// the fluid amount over nine (8/9 for a source).
fn water_height<W: MobWorld + ?Sized>(world: &W, cell: IVec3) -> f64 {
    if world.block(cell + IVec3::Y).is_some_and(|b| b.is_water()) {
        return 1.0;
    }
    world.block(cell).and_then(|b| b.water_level()).map_or(0.0, |level| f64::from(8 - level.min(7)) / 9.0)
}

fn triangle(rng: &mut Rng, mean: f64, scale: f64) -> f64 {
    mean + (f64::from(rng.next_f32()) - f64::from(rng.next_f32())) * scale
}

/// The loot context a reel is rolled in: the conditions the fishing
/// tables test.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CatchContext {
    /// `type_specific/fishing_hook` `in_open_water`.
    pub open_water: bool,
    /// The hook's biome is jungle, sparse jungle or bamboo jungle.
    pub jungle: bool,
}

impl CatchContext {
    fn allows(self, condition: Condition) -> bool {
        match condition {
            Condition::Always => true,
            Condition::InOpenWater => self.open_water,
            Condition::JungleBiome => self.jungle,
        }
    }
}

/// Java 26.3 `gameplay/fishing` with `luck` (Luck of the Sea): junk, fish or
/// (in open water) treasure. Closed water keeps junk and fish; only the
/// treasure entry is conditioned. `None` when every weight is zero.
pub fn roll_catch<R: Random>(rng: &mut R, luck: i32, ctx: CatchContext) -> Option<Stack> {
    let category = choose(rng, &fishing::CATEGORIES, luck, ctx)?.value;
    let loot = choose(rng, category.table(), luck, ctx)?.value;
    Some(loot_stack(rng, &loot))
}

/// Java's `LootPool.addRandomItem`: eligible entries with a positive
/// weight; a lone one is taken without a roll, otherwise `nextInt(total)`.
fn choose<'a, T, R: Random>(
    rng: &mut R,
    entries: &'a [Entry<T>],
    luck: i32,
    ctx: CatchContext,
) -> Option<&'a Entry<T>> {
    let eligible = |e: &&Entry<T>| ctx.allows(e.condition) && e.weight(luck) > 0;
    let (count, total) = entries.iter().filter(eligible).fold((0, 0), |(n, t), e| (n + 1, t + e.weight(luck)));
    if count == 0 {
        return None;
    }
    if count == 1 {
        return entries.iter().find(eligible);
    }
    let mut roll = rng.bounded(total as u32) as i32;
    for entry in entries.iter().filter(eligible) {
        roll -= entry.weight(luck);
        if roll < 0 {
            return Some(entry);
        }
    }
    None
}

/// An item entry's stack after `set_count`, `set_damage` and
/// `enchant_with_levels`, drawing as Java's functions do: `set_damage`'s
/// uniform is `Mth.nextFloat(min, max)` (one `nextFloat`), and
/// `enchant_with_levels` runs `selectEnchantment` on the same random.
fn loot_stack<R: Random>(rng: &mut R, loot: &Loot) -> Stack {
    let mut stack = Stack::new(loot.item, loot.count);
    if let (Some((min, max)), Some(durability)) = (loot.damage, loot.item.durability()) {
        let fraction = if min >= max { min } else { rng.float() * (max - min) + min };
        stack.damage = set_damage(fraction, durability);
    }
    if let Some(levels) = loot.enchant_levels {
        (stack.item, stack.enchants) = crate::enchant::enchant_with_levels(rng, stack.item, levels);
    }
    stack
}

/// The entities' generator as a loot random (tests and callers without a
/// world sequence).
impl Random for Rng {
    fn bounded(&mut self, n: u32) -> u32 {
        self.next_int(n)
    }
    fn boolean(&mut self) -> bool {
        self.next_int(2) == 1
    }
    fn float(&mut self) -> f32 {
        self.next_f32()
    }
}

/// Java's `SetItemDamageFunction` (not additive): `fraction` is the
/// durability *remaining*, so damage is `floor((1 - clamp(fraction)) * max)`.
pub fn set_damage(fraction: f32, durability: u16) -> u16 {
    ((1.0 - fraction.clamp(0.0, 1.0)) * f32::from(durability)).floor() as u16
}

/// Java's 5×4×5 open-water column: two water layers under two of air.
fn open_water<W: MobWorld + ?Sized>(world: &W, origin: IVec3) -> bool {
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Above,
        Inside,
        Invalid,
    }
    let mut previous = Kind::Invalid;
    for dy in -1..=2 {
        let mut layer = None;
        for dz in -2..=2 {
            for dx in -2..=2 {
                let cell = match world.block(origin + IVec3::new(dx, dy, dz)) {
                    Some(b) if b == Block::WATER || crate::world::bubble::is_column(b) => Kind::Inside,
                    Some(Block::AIR) => Kind::Above,
                    _ => Kind::Invalid,
                };
                layer = Some(match layer {
                    None => cell,
                    Some(kind) if kind == cell => kind,
                    _ => Kind::Invalid,
                });
            }
        }
        let layer = layer.unwrap_or(Kind::Invalid);
        let bad = layer == Kind::Invalid
            || (layer == Kind::Above && previous == Kind::Invalid)
            || (layer == Kind::Inside && previous == Kind::Above);
        if bad {
            return false;
        }
        previous = layer;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Item;
    use crate::physics::{BlockSource, test_util::Grid};
    use crate::world::block::Block;

    struct Pond {
        grid: Grid,
        rain: bool,
        sky: bool,
    }

    impl BlockSource for Pond {
        fn block(&self, p: IVec3) -> Option<Block> {
            self.grid.block(p)
        }
    }

    impl MobWorld for Pond {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, _: i32, _: i32) -> Option<i32> {
            Some(1)
        }
        fn exposed(&self, p: IVec3) -> bool {
            self.sky && p.y >= 2
        }
        fn rains_on(&self, _: IVec3) -> bool {
            self.rain
        }
    }

    /// v1.14 Track 8: `getFluidState(..).is(Fluids.WATER)`: a source, not
    /// water that flows.
    #[test]
    fn a_fish_shows_in_still_water_only() {
        let mut p = pond();
        let at = DVec3::new(0.5, 2.0, 0.5);
        assert!(wet(&p, at));
        for flowing in [Block(24), Block(30), Block(31)] {
            assert!(flowing.is_water());
            p.grid.set(IVec3::new(0, 1, 0), flowing);
            assert!(!wet(&p, at), "{flowing:?}");
        }
    }

    fn pond() -> Pond {
        let mut grid = Grid::flat(0);
        for y in 0..=1 {
            for z in -2..=2 {
                for x in -2..=2 {
                    grid.set(IVec3::new(x, y, z), Block::WATER);
                }
            }
        }
        Pond { grid, rain: false, sky: true }
    }

    fn host_ctx() -> Ctx {
        Ctx::overworld(vec![super::super::Target::new(PlayerId::HOST, DVec3::new(0.5, 2.0, 0.5), true)], 1.0)
    }

    /// Java 26.4.1 server probe, a hook 0.1 above stone moving down 0.25
    /// blocks per tick. The ray hits once. The box lands the next tick,
    /// then a stationary move clears onGround even with stone still there.
    #[test]
    fn bobber_checks_the_ground_again_after_landing() {
        let mut world = Grid::flat(-10);
        world.set(IVec3::ZERO, Block::STONE);
        let mut rng = Rng::new(2);
        let mut b = Bobber::cast(PlayerId::HOST, DVec3::new(0.5, 1.1, 0.5), DVec3::NEG_Y, 0, 0, &mut rng);
        b.vel = DVec3::NEG_Y * 5.0;
        let ctx = host_ctx();
        let heights = [1.0600000006705523, 1.0, 1.0, 1.0, 1.0, 0.9700000006705523, 0.9124000019580126];
        for (i, y) in heights.into_iter().enumerate() {
            if i == 4 {
                world.set(IVec3::ZERO, Block::AIR);
            }
            assert!(b.update(0.05, &world, &mut rng, &ctx, &[], &MobIndex::default(), &Default::default()));
            assert_eq!(b.struck.take(), (i == 0).then_some(IVec3::ZERO), "tick {i}");
            assert_eq!(b.retrieve(&mut rng, &mut Rng::new(3), 0, false).wear, if i == 1 || i == 3 { 2 } else { 0 });
            assert!((b.pos.y - y).abs() < 1e-10, "tick {i}: {}", b.pos.y);
        }
        assert_eq!(b.ground_ticks, 0);
    }

    #[test]
    fn support_under_the_edge_of_the_hook_does_not_age_it_continuously() {
        let mut world = Grid::flat(-10);
        world.set(IVec3::ZERO, Block::STONE);
        let mut rng = Rng::new(2);
        let mut b = Bobber::cast(PlayerId::HOST, DVec3::new(-0.1, 1.01, 0.5), DVec3::NEG_Y, 0, 0, &mut rng);
        b.vel = DVec3::ZERO;
        let ctx = host_ctx();
        let index = MobIndex::default();
        let boss = Default::default();
        // The server probe still had its hook after 1,204 ticks. Only
        // its box reaches the block, so there's no ray hit.
        for i in 0..1204 {
            assert!(b.update(0.05, &world, &mut rng, &ctx, &[], &index, &boss));
            assert_eq!(b.pos.y, 1.0);
            assert_eq!(b.on_ground, i % 2 == 0);
            assert_eq!(b.struck, None);
        }
        world.set(IVec3::ZERO, Block::AIR);
        assert!(b.update(0.05, &world, &mut rng, &ctx, &[], &index, &boss));
        assert!(b.pos.y < 1.0);
        assert!(!b.on_ground);
    }

    #[test]
    fn a_bobber_touching_a_wall_has_no_ground_below_it() {
        let mut world = Grid::flat(-10);
        world.set(IVec3::ZERO, Block::STONE);
        let mut rng = Rng::new(2);
        let mut b = Bobber::cast(PlayerId::HOST, DVec3::new(-0.24, 0.5, 0.5), DVec3::X, 0, 0, &mut rng);
        b.vel = DVec3::X * 12.0;
        for _ in 0..4 {
            assert!(b.update(0.05, &world, &mut rng, &host_ctx(), &[], &MobIndex::default(), &Default::default()));
            assert!(!b.on_ground);
        }
        assert_eq!(b.pos.x, -0.125, "the edge of the 0.25-wide box touches the wall");
        assert!(b.vel.y < 0.0);
    }

    #[test]
    fn lure_shortens_the_wait_and_a_bite_is_a_short_window() {
        let world = pond();
        let mut rng = Rng::new(4);
        let mut bobber = Bobber::cast(PlayerId::HOST, DVec3::new(0.5, 1.2, 0.5), DVec3::Y, 0, 0, &mut rng);
        bobber.state = State::Bobbing;
        bobber.tick_bite(&world, IVec3::new(0, 1, 0), &mut rng);
        assert!((100..=600).contains(&(bobber.time_until_lured)), "plain wait {}", bobber.time_until_lured);
        bobber.time_until_lured = 0;
        bobber.lure = 3;
        bobber.tick_bite(&world, IVec3::new(0, 1, 0), &mut rng);
        assert!((-200..=300).contains(&bobber.time_until_lured), "lure iii subtracts 300: {}", bobber.time_until_lured);

        bobber.lure = 0;
        bobber.time_until_lured = 1;
        bobber.time_until_hooked = 0;
        bobber.nibble = 0;
        bobber.tick_bite(&world, IVec3::new(0, 1, 0), &mut rng);
        let hops = bobber.time_until_hooked;
        assert!((20..=80).contains(&hops));
        for _ in 0..hops {
            bobber.tick_bite(&world, IVec3::new(0, 1, 0), &mut rng);
        }
        assert!(bobber.biting);
        assert!((20..=40).contains(&bobber.nibble));
    }

    #[test]
    fn the_bobber_lands_in_water_and_open_water_is_a_clear_column() {
        let world = pond();
        let mut rng = Rng::new(2);
        let mut bobber =
            Bobber::cast(PlayerId::HOST, DVec3::new(0.5, 4.0, 0.5), DVec3::new(0.0, -1.0, 0.0), 0, 0, &mut rng);
        let ctx = host_ctx();
        for _ in 0..40 {
            assert!(bobber.update(1.0 / 20.0, &world, &mut rng, &ctx, &[], &MobIndex::default(), &Default::default()));
        }
        assert_eq!(bobber.state, State::Bobbing, "pos {:?}", bobber.pos);
        assert!(open_water(&world, IVec3::new(0, 1, 0)));
        let mut blocked = pond();
        blocked.grid.set(IVec3::new(0, 0, 0), Block::STONE);
        assert!(!open_water(&blocked, IVec3::new(0, 1, 0)));
    }

    #[test]
    fn all_four_java_fish_are_obtainable_by_reeling() {
        let mut rng = Rng::new(99);
        let mut seen = [false; 4];
        let ctx = CatchContext { open_water: true, jungle: false };
        for _ in 0..4000 {
            let catch = roll_catch(&mut rng, 0, ctx).unwrap();
            for (i, entry) in fishing::FISH.iter().enumerate() {
                seen[i] |= catch.item == entry.value.item;
            }
        }
        assert!(seen.into_iter().all(|b| b));
    }

    #[test]
    fn closed_water_still_catches_fish_but_never_treasure() {
        assert_eq!((Item::COD.food(), Item::COOKED_SALMON.food()), (Some((2, 0.4)), Some((6, 9.6))));
        assert_eq!(Item::FISHING_ROD.durability(), Some(64));
        assert_eq!(crate::world::furnace::smelt(Item::SALMON), Some(Item::COOKED_SALMON));
        let mut rng = Rng::new(9);
        let mut fish = 0;
        for _ in 0..2000 {
            let stack = roll_catch(&mut rng, 0, CatchContext::default()).unwrap();
            assert!(!fishing::TREASURE.iter().any(|e| e.value.item == stack.item && e.value.enchant_levels.is_none()));
            assert!(stack.enchants.is_empty() && stack.item != Item::ENCHANTED_BOOK, "{}", stack.item.name());
            fish += usize::from(fishing::FISH.iter().any(|e| e.value.item == stack.item));
        }
        // Java: 85 of 95 weight in closed water.
        assert!((1700..1880).contains(&fish), "closed-water fish {fish}");
        // Luck past both junk and fish weights leaves nothing in closed water.
        assert_eq!(roll_catch(&mut rng, 85, CatchContext::default()), None);
        assert_eq!(set_damage(0.0, 64), 64);
        assert_eq!(set_damage(0.9, 64), 6);
        assert_eq!(set_damage(1.0, 64), 0);
    }

    /// Java's spring keeps the hook riding the water surface (8/9 of the cell),
    /// jittering by its random weight, and dips while a fish bites.
    #[test]
    fn the_hook_bobs_around_the_water_surface() {
        let world = pond();
        let mut rng = Rng::new(8);
        let mut bobber = Bobber::cast(PlayerId::HOST, DVec3::new(0.5, 1.5, 0.5), DVec3::NEG_Y, 0, 0, &mut rng);
        bobber.state = State::Bobbing;
        bobber.vel = DVec3::new(0.0, -2.0, 0.0);
        let ctx = host_ctx();
        let mut heights = Vec::new();
        for tick in 0..400 {
            assert!(bobber.update(0.05, &world, &mut rng, &ctx, &[], &MobIndex::default(), &Default::default()));
            if tick >= 100 && !bobber.biting {
                heights.push(bobber.pos.y);
            }
        }
        let mean = heights.iter().sum::<f64>() / heights.len() as f64;
        assert!((mean - (1.0 + 8.0 / 9.0)).abs() < 0.15, "rides the surface at {mean}");
        assert!(heights.iter().all(|y| (1.4..2.2).contains(y)), "bounded bob");
    }

    /// v1.14 Track 19: `onSyncedDataUpdated`: a bite pulls the hook 0.24 to
    /// 0.4 of a block down in its tick, and the spring brings it back.
    #[test]
    fn a_bite_pulls_the_hook_under() {
        let world = pond();
        let mut rng = Rng::new(8);
        let mut bobber = Bobber::cast(PlayerId::HOST, DVec3::new(0.5, 1.8, 0.5), DVec3::NEG_Y, 0, 0, &mut rng);
        bobber.state = State::Bobbing;
        bobber.vel = DVec3::ZERO;
        bobber.time_until_hooked = 1;
        let ctx = host_ctx();
        let mut tick = |b: &mut Bobber| {
            let from = b.pos.y;
            assert!(b.update(0.05, &world, &mut rng, &ctx, &[], &MobIndex::default(), &Default::default()));
            b.pos.y - from
        };
        let mut fell = 0.0;
        while !bobber.biting {
            fell = tick(&mut bobber);
        }
        assert!((-0.4..=-0.24).contains(&fell), "{fell}");
        assert!(tick(&mut bobber) < -0.1, "and on for a while");
    }

    /// R13: the catch is rolled from the world's `minecraft:gameplay/fishing`
    /// random sequence (the table's `random_sequence`), which the reel
    /// advances; the hook's own random only gives the experience.
    #[test]
    fn a_reel_rolls_the_world_fishing_sequence() {
        use crate::world::loot::{RandomSequences, Xoroshiro};
        let key = "minecraft:gameplay/fishing";
        let mut rng = Rng::new(5);
        let mut bobber = Bobber::cast(PlayerId::HOST, DVec3::new(0.5, 1.2, 0.5), DVec3::Y, 0, 0, &mut rng);
        bobber.biting = true;
        bobber.open_water = true;
        let ctx = CatchContext { open_water: true, jungle: false };
        let mut expected = Xoroshiro::sequence(42, key);
        let mut sequences = RandomSequences::default();
        for _ in 0..30 {
            let want = roll_catch(&mut expected, 0, ctx);
            let mut world = *sequences.get(42, key);
            let got = bobber.retrieve(&mut rng, &mut world, 0, false).catch;
            *sequences.get(42, key) = world;
            assert_eq!(got, want);
            // A save and load between reels resumes the sequence.
            sequences = RandomSequences::load(&sequences.serialize()).unwrap();
        }
        assert_eq!(sequences.sequences[key], expected);
    }

    #[test]
    fn luck_and_the_jungle_biome_are_read_when_the_line_is_reeled() {
        let mut rng = Rng::new(5);
        let mut bobber = Bobber::cast(PlayerId::HOST, DVec3::new(0.5, 1.2, 0.5), DVec3::Y, 0, 0, &mut rng);
        bobber.biting = true;
        bobber.open_water = true;
        let junk_bamboo = |jungle: bool, luck: i32| {
            let mut rng = Rng::new(21);
            (0..6000)
                .filter(|_| {
                    bobber
                        .retrieve(&mut Rng::new(1), &mut rng, luck, jungle)
                        .catch
                        .is_some_and(|s| s.item == Item::from_block(crate::world::overworld_blocks::BAMBOO))
                })
                .count()
        };
        assert_eq!(junk_bamboo(false, 0), 0);
        assert!(junk_bamboo(true, 0) > 0);
        // Bad Luck (-1 per level) shifts weight from treasure to junk; Luck does the opposite.
        let treasure = |luck: i32| {
            let mut rng = Rng::new(22);
            (0..6000)
                .filter(|_| {
                    let catch = bobber.retrieve(&mut Rng::new(1), &mut rng, luck, false).catch.unwrap();
                    fishing::TREASURE.iter().any(|e| e.value.item == catch.item)
                })
                .count()
        };
        assert!(
            treasure(2) > treasure(0) && treasure(0) > treasure(-2),
            "{} {} {}",
            treasure(2),
            treasure(0),
            treasure(-2)
        );
    }
}
