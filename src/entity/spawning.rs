//! Natural population and cage activation; independent of rendering and input.
use super::*;

#[cfg(test)]
mod tests;

/// NoiseBasedChunkGenerator uses a separate legacy decoration random for
/// a chunk's herd. Entity-specific rolls don't advance it. Built-in saves
/// retain their existing shared stream and draw order.
struct HerdRolls(Option<crate::enchant::JavaRandom>);

impl HerdRolls {
    fn new(dimension: Dimension, seed: u64, origin: glam::IVec2) -> Self {
        use crate::enchant::JavaRandom;
        Self(matches!(dimension, Dimension::Custom(_)).then(|| {
            let seed = seed as i64;
            let mut rng = JavaRandom::new(seed);
            let x = i64::from(origin.x).wrapping_mul(rng.next_long() | 1);
            let z = i64::from(origin.y).wrapping_mul(rng.next_long() | 1);
            JavaRandom::new(x.wrapping_add(z) ^ seed)
        }))
    }

    fn int(&mut self, rng: &mut Rng, bound: u32) -> u32 {
        self.0.as_mut().map_or_else(|| rng.next_int(bound), |r| r.next_bounded(bound as i32) as u32)
    }

    fn float(&mut self, rng: &mut Rng) -> f32 {
        self.0.as_mut().map_or_else(|| rng.next_f32(), |r| r.next_float())
    }
}

/// NoiseBasedChunkGenerator.spawnOriginalMobs follows the noise settings,
/// independently of the dimension type. Keep the built-in tick gates.
pub(super) fn generation_enabled(dimension: Dimension) -> bool {
    use crate::world::world_type::WorldKind;
    match dimension {
        Dimension::Custom(level) => {
            let terrain = &level.definition().terrain;
            terrain.shape != Dimension::End && !matches!(terrain.kind, WorldKind::Flat(_) | WorldKind::Debug)
        }
        _ => dimension == Dimension::Overworld,
    }
}

/// Creature entries with NO_RESTRICTIONS or no registered placement.
fn unrestricted(kind: MobKind) -> bool {
    use MobKind::*;
    matches!(kind, Fox | Panda | TraderLlama | Sniffer | Tadpole | Bee | Allay)
}

/// SpawnPlacements.isSpawnPositionOk runs at the unadjusted x/z. Failing
/// this test moves the walk, unlike failing the species rules afterwards.
fn generation_placement<W: MobWorld + ?Sized>(world: &W, kind: MobKind, cell: IVec3) -> bool {
    if unrestricted(kind) {
        return true;
    }
    if !world.spawn_inside_border(cell) {
        return false;
    }
    if kind == MobKind::Strider {
        return world.block(cell).is_some_and(Block::is_lava);
    }
    world.block(cell - IVec3::Y).is_some_and(|b| monster_spawns::valid_spawn_floor(b, kind))
        && [cell, cell + IVec3::Y]
            .into_iter()
            .all(|p| world.block(p).is_some_and(|b| monster_spawns::valid_empty_cell(b, kind)))
}

/// NaturalSpawner.getTopNonCollidingPos. In a roofed level, pass
/// *through* the roof and its first air gap. The search ends in the
/// first non-air cell, which can be lava for a strider.
fn generation_cell<W: MobWorld + ?Sized>(
    world: &W,
    dimension: Dimension,
    kind: MobKind,
    x: i32,
    z: i32,
) -> Option<IVec3> {
    use crate::world::{heightmap::Heightmap, terrain::Generation};
    let min = dimension.min_y();
    let generation = world.terrain_generation();
    if generation < Generation::V13 && !matches!(dimension, Dimension::Custom(_)) {
        // Preserve the original Overworld heightmap for existing worlds.
        let mut top = world.world_surface(x, z)?;
        while top > min
            && world.block(IVec3::new(x, top, z)).is_some_and(|b| b.is_leaves() || (!b.is_solid() && !b.is_fluid()))
        {
            top -= 1;
        }
        return Some(IVec3::new(x, top + 1, z));
    }
    let leaves = matches!(kind, MobKind::Ocelot | MobKind::Parrot);
    let map = if leaves { Heightmap::MotionBlocking } else { Heightmap::MotionBlockingNoLeaves };
    let height = if generation >= Generation::V13 {
        // First herds are marked once on the loaded column. Unlike the
        // terrain beneath them they can follow the current pack's tags.
        world.loaded_heightmap(map, x, z)?
    } else {
        // Older custom levels already counted water held in leaves.
        let mut top = world.world_surface(x, z)?.min(dimension.max_y() - 1);
        loop {
            if top < min {
                return None;
            }
            let b = world.block(IVec3::new(x, top, z))?;
            if map.generated(generation, b) || b.holds_water() {
                break top + 1;
            }
            top -= 1;
        }
    };
    let mut p = IVec3::new(x, height, z);
    if dimension.has_ceiling() {
        loop {
            p.y -= 1;
            if p.y <= min {
                return None;
            }
            if world.block(p)? == Block::AIR {
                break;
            }
        }
        p.y -= 1;
        while p.y > min && world.block(p)? == Block::AIR {
            p.y -= 1;
        }
    }
    // ON_GROUND.adjustSpawnPosition. IN_LAVA retains the scan's result.
    if !unrestricted(kind)
        && kind != MobKind::Strider
        && world.block(p - IVec3::Y).is_some_and(path::pathfindable_on_land)
    {
        p.y -= 1;
    }
    (p.y >= min && p.y < dimension.max_y()).then_some(p)
}

impl Entities {
    pub(super) fn natural_spawn<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        difficulty: crate::simulation::difficulty::Difficulty,
    ) {
        self.spawn_categories(world, ctx, difficulty);
    }

    /// `ServerChunkCache.tickChunks`: fresh counts and one category filter
    /// per tick, then chunk order followed by category order.
    fn spawn_categories<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        difficulty: crate::simulation::difficulty::Difficulty,
    ) {
        use category::MobCategory;
        if !world.spawn_light_settled() {
            return;
        }
        let players: Vec<_> = ctx.players.iter().filter(|t| !t.spectator).map(|t| t.pos).collect();
        if players.is_empty() {
            return;
        }
        let mut state =
            category::SpawnState::new(&players, &self.mobs, |c| world.has_world_surface(c.x * 16 + 8, c.y * 16 + 8));
        let enabled = MobCategory::SPAWNING.map(|c| {
            // `spawnEnemies` is spawn_mobs && spawn_monsters; Peaceful
            // monsters fail their own spawn rules. Ambient bats also run here.
            (c.friendly()
                || (self.monster_spawning && difficulty != crate::simulation::difficulty::Difficulty::Peaceful))
                && (!c.persistent() || self.spawn_ticks.is_multiple_of(400))
                && state.global_room(c)
        });
        if !enabled.iter().any(|&e| e) {
            return;
        }
        let mut structures = Vec::new();
        for p in &players {
            for b in world.structures_near(p.floor().as_ivec3(), 160) {
                if !structures
                    .iter()
                    .any(|other: &std::sync::Arc<crate::world::temples::Built>| other.bounds.min == b.bounds.min)
                {
                    structures.push(b);
                }
            }
        }
        let rules =
            monster_spawns::SpawnRules { dimension: ctx.dimension, light: ctx.spawn_light, moon: self.moon_brightness };
        // `isNaturalSpawningAllowed`: spawn attempts need an entity-ticking chunk,
        // although every chunk within eight still counts toward the global cap.
        let mut order = std::mem::take(&mut state.chunks);
        order.retain(|c| world.entity_ticking(IVec3::new(c.x * 16 + 8, 0, c.y * 16 + 8)));
        crate::world::loot::shuffle(&mut order, &mut self.rng);
        for c in order {
            for (category, enabled) in MobCategory::SPAWNING.into_iter().zip(enabled) {
                if !enabled || !state.local_room(category, c) {
                    continue;
                }
                let x = c.x * 16 + self.rng.next_int(16) as i32;
                let z = c.y * 16 + self.rng.next_int(16) as i32;
                let Some(top) = world.world_surface(x, z) else { continue };
                let min = ctx.dimension.min_y();
                if top < min {
                    continue;
                }
                let y = min + self.rng.next_int((top + 2 - min) as u32) as i32;
                if y <= min {
                    continue;
                }
                self.category_packs(world, ctx, IVec3::new(x, y, z), rules, &mut state, category, &structures);
            }
        }
    }

    /// Generation is asynchronous and uses 32-block voxel chunks. Consume
    /// each 16-block column when it first becomes fully loaded, with a saved
    /// marker so unload/reload and cleared herds cannot regenerate animals.
    pub(super) fn populate_generation<W: MobWorld + ?Sized>(&mut self, world: &W, dimension: Dimension) {
        let revision = world.generation_columns_revision();
        if revision.is_some() && revision == self.generation_seen {
            return;
        }
        self.generation_seen = revision;
        let mut ready = Vec::new();
        world.generation_columns(&mut |c| {
            if !self.generation_populated.contains(&c) {
                ready.push(c);
            }
        });
        ready.sort_unstable_by_key(|c| (c.y, c.x));
        for c in ready {
            self.generation_populated.insert(c);
            self.generation_chunk(world, c, dimension);
        }
    }

    /// `NaturalSpawner.spawnMobsForChunkGeneration`: uncapped creature
    /// herds, weighted by the source biome, up to four attempts per member.
    pub fn spawn_mobs_for_chunk_generation<W: MobWorld + ?Sized>(&mut self, world: &W, chunk: glam::IVec2) {
        let dimension = world.generation_dimension();
        if generation_enabled(dimension) {
            self.generation_chunk(world, chunk, dimension);
        }
    }

    fn generation_chunk<W: MobWorld + ?Sized>(&mut self, world: &W, chunk: glam::IVec2, dimension: Dimension) {
        use category::MobCategory;
        let origin = chunk * 16;
        let biome = if matches!(dimension, Dimension::Custom(_)) {
            // 26.4.1 reads SPAWN_MOBS independently of player presence.
            // Preserve existing built-in herd behavior across upgrades.
            if !self.generation_spawning {
                return;
            }
            // NoiseBasedChunkGenerator reads the biome at the uppermost
            // block, even when the surface lies in a different biome.
            let p = IVec3::new(origin.x, dimension.max_y() - 1, origin.y);
            let Some(b) = crate::world::terrain::Biome::from_name(world.biome_id(p)) else { return };
            b
        } else {
            world.biome(origin.x, origin.y)
        };
        let list = spawn_lists::biome_list(biome, MobCategory::Creature);
        // v1.13 Track 3: custom mobs join the herds.
        let own = custom::spawning::list(MobCategory::Creature, || biome.name());
        if list.is_empty() && own.is_none() {
            return;
        }
        // The entity rolls also stay local to the chunk, independent of
        // population order and of the active level's simulation random.
        let seed = world.seed()
            ^ (chunk.x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ (chunk.y as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
        let shared = std::mem::replace(&mut self.rng, Rng::new(seed));
        self.generation_herds(world, dimension, chunk, biome, (list, own));
        self.rng = shared;
    }

    fn generation_herds<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        dimension: Dimension,
        chunk: glam::IVec2,
        biome: crate::world::terrain::Biome,
        (list, own): (&'static [monster_spawns::MonsterSpawn], Option<crate::mods::mobs::spawning::List>),
    ) {
        let origin = chunk * 16;
        let mut rolls = HerdRolls::new(dimension, world.seed(), origin);
        let rules = monster_spawns::SpawnRules {
            dimension,
            light: crate::simulation::lighting::SpawnLight::DAY,
            moon: self.moon_brightness,
        };
        while rolls.float(&mut self.rng) < spawn_lists::generation_probability(biome) {
            let Some(entry) = custom::spawning::pick_with(list, own.as_ref(), |n| rolls.int(&mut self.rng, n)) else {
                break;
            };
            let (min, max) = entry.group();
            // A ConstantInt takes no draw, unlike a UniformInt.
            let count =
                if min == max && rolls.0.is_some() { min } else { min + rolls.int(&mut self.rng, max - min + 1) };
            let mut x = origin.x + rolls.int(&mut self.rng, 16) as i32;
            let mut z = origin.y + rolls.int(&mut self.rng, 16) as i32;
            let (start_x, start_z) = (x, z);
            let Some(kind) = entry.kind() else { continue };
            let mut group = monster_spawns::PackGroup::default();
            for _ in 0..count {
                for _ in 0..4 {
                    let candidate = generation_cell(world, dimension, kind, x, z)
                        .filter(|&p| rolls.0.is_none() || generation_placement(world, kind, p));
                    let ok = if let Some(cell) = candidate {
                        let width = kind.shape().half_width * 2.0;
                        let pos = DVec3::new(
                            (x as f64).clamp(origin.x as f64 + width, (origin.x + 16) as f64 - width),
                            cell.y as f64,
                            (z as f64).clamp(origin.y as f64 + width, (origin.y + 16) as f64 - width),
                        );
                        let feet = pos.floor().as_ivec3();
                        let ok = match entry.custom() {
                            None => spawn_rules::spot_ok(world, kind, feet, rules, &mut self.rng),
                            Some(def) => custom::spawning::spot_ok(world, def, feet, rules, &mut self.rng),
                        } && !physics::overlaps_solid(world, pos, kind.shape());
                        if !ok && rolls.0.is_some() {
                            // This attempt reached the species and collision
                            // checks. Java retries without a position draw.
                            continue;
                        }
                        if ok {
                            let before = self.mobs.len();
                            if let Some(r) = &mut rolls.0 {
                                let yaw = (r.next_float() * 360.0 + 90.0).to_radians();
                                self.spawn_natural_facing(kind, pos, biome, &mut group, yaw);
                            } else {
                                self.spawn_natural(kind, pos, biome, &mut group);
                            }
                            if let Some(def) = entry.custom() {
                                self.dress_natural(before, def);
                            }
                        }
                        ok
                    } else if matches!(dimension, Dimension::Custom(_)) {
                        // A sealed roof or a void column still gets the
                        // remaining attempts at neighbouring positions.
                        false
                    } else {
                        break;
                    };
                    let mut step = || rolls.int(&mut self.rng, 5) as i32 - rolls.int(&mut self.rng, 5) as i32;
                    x += step();
                    z += step();
                    while x < origin.x || x >= origin.x + 16 || z < origin.y || z >= origin.y + 16 {
                        x = start_x + step();
                        z = start_z + step();
                    }
                    if ok {
                        break;
                    }
                }
            }
        }
    }

    /// Java's spawner logic: a spawner with a player within 16 blocks waits
    /// out its delay, then tries four spots up to 4 blocks away (and a block
    /// up or down) with room for its mob, unless six are already around.
    /// Light and ground don't matter. Nearby cages give off smoke and flame
    /// on the existing visual roll (about six times a second) so this tick
    /// does not change the spawner RNG stream.
    pub(super) fn run_spawners<W: MobWorld + ?Sized>(&mut self, dt: f32, world: &W, ctx: &Ctx) {
        // The game took the last tick's before this one; a simulation that
        // shows no cages leaves them.
        self.spawner_waits.clear();
        let spawners = world.spawners();
        self.spawner_delays.retain(|p, _| spawners.iter().any(|(q, _)| q == p));
        for (cell, kind) in spawners {
            let centre = cell.as_dvec3() + DVec3::splat(0.5);
            if !ctx.players.iter().any(|t| t.alive && t.pos.distance_squared(centre) < SPAWNER_RANGE * SPAWNER_RANGE) {
                continue;
            }
            let delay = self.spawner_delays.entry(cell).or_insert(1.0);
            *delay -= dt;
            if *delay > 0.0 {
                continue;
            }
            *delay = 0.0;
            if self.spawn_cage(world, cell, kind, SPAWNER_TRIES, SPAWNER_CROWD, SPAWNER_REACH) {
                let next = self.rng.range(SPAWNER_DELAY.0, SPAWNER_DELAY.1);
                self.spawner_delays.insert(cell, next);
                self.spawner_waits.push(cell);
            }
        }
    }

    /// Each cart carries a separate clock, even when two share a cell.
    pub(super) fn tick_cart_spawners<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx) {
        for i in 0..self.minecarts.len() {
            let cart = &mut self.minecarts[i];
            let Some(cage) = cart.cage.as_deref_mut() else { continue };
            let cell = cart.pos.floor().as_ivec3();
            let centre = cell.as_dvec3() + DVec3::splat(0.5);
            let range = f64::from(cage.player_range);
            if !world.entity_ticking(cell)
                || !ctx
                    .players
                    .iter()
                    .any(|p| p.alive && !p.spectator && (range <= 0. || p.pos.distance_squared(centre) < range * range))
            {
                continue;
            }
            if cage.delay == -1 {
                cage.reset(&mut self.rng);
            }
            if cage.delay > 0 {
                cage.delay -= 1;
                continue;
            }
            let Some(kind) = cage.mob else {
                cage.reset(&mut self.rng);
                continue;
            };
            if self.difficulty == crate::simulation::difficulty::Difficulty::Peaceful && kind.despawns_in_peaceful() {
                continue;
            }
            // A command cannot force unbounded work in one simulation tick.
            let tries = cage.spawn_count.clamp(0, 64) as usize;
            let nearby = cage.max_nearby.max(0) as usize;
            let reach = f64::from(cage.spawn_range.max(0));
            if self.spawn_cage(world, cell, kind, tries, nearby, reach)
                && let Some(cage) = self.minecarts[i].cage.as_deref_mut()
            {
                cage.reset(&mut self.rng);
            }
        }
    }

    /// Shared placement, population checks and spawn events for stationary
    /// and moving cages. True when BaseSpawner should roll a fresh delay.
    fn spawn_cage<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        cell: IVec3,
        kind: MobKind,
        tries: usize,
        nearby: usize,
        spawn_range: f64,
    ) -> bool {
        let centre = cell.as_dvec3() + DVec3::splat(0.5);
        let reach = spawn_range + 0.5;
        let crowd = self
            .mobs
            .iter()
            .filter(|m| m.kind == kind && m.alive() && (m.pos - centre).abs().cmple(DVec3::splat(reach)).all())
            .count();
        let mut spawned = crowd >= nearby;
        for _ in 0..tries.min(nearby.saturating_sub(crowd)) {
            let mut r = || (self.rng.next_f32() - self.rng.next_f32()) as f64 * spawn_range;
            let (dx, dz) = (r(), r());
            let dy = (self.rng.next_f32() * 3.0).floor() as f64 - 1.0;
            let pos = DVec3::new(centre.x + dx, cell.y as f64 + dy, centre.z + dz);
            let shape = kind.shape();
            if !world.loaded(pos.floor().as_ivec3())
                || physics::overlaps_solid(world, pos, shape)
                || physics::is_fluid_at(world, pos)
            {
                continue;
            }
            self.spawn(kind, pos);
            spawned = true;
            let new = self.mobs.len() - 1;
            // v1.14 Track 8: level event 2004, and `Mob.spawnAnim`.
            self.particles.push(crate::particles::Request::event(cell, crate::particles::Event::MobSpawn, 0));
            self.spawn_anim(pos, kind);
            // v1.0 Track 9: `BaseSpawner.serverTick` posts `entity_place`
            // at the spawner, from the new mob.
            if let Some(m) = self.mobs.last() {
                let source = super::warden::mob_source(m);
                self.sculk.post(centre, crate::world::vibration::GameEvent::EntityPlace, source, None);
            }
            // v1.14 Track 5: `finalizeSpawn(SPAWNER)`'s riders.
            self.finalize_company(Some(world.cave_biome(pos.floor().as_ivec3())), new);
        }
        spawned
    }
}

/// StructureSpawnOverride / ChunkGenerator.getMobsAt. The structures' actual
/// VoxelCraft bounds stand in for Java piece/structure bounds (see evidence).
/// `biome` is the cell's `cave_biome` when the caller already looked it up.
pub(super) fn spawn_list<W: MobWorld + ?Sized>(
    world: &W,
    category: category::MobCategory,
    dimension: Dimension,
    cell: IVec3,
    structures: &[std::sync::Arc<crate::world::temples::Built>],
    biome: Option<crate::world::terrain::Biome>,
) -> &'static [monster_spawns::MonsterSpawn] {
    if let Some(list) = structure_list(world, category, dimension, cell, structures) {
        return list;
    }
    // Custom levels resolve every family through the block biome,
    // including per-block edits. The shape only decides which structures
    // can override that biome's list.
    match dimension {
        Dimension::Nether => spawn_lists::dimension_list(
            world.nether_biome_at(cell).unwrap_or(crate::world::nether_biome::NetherBiome::NetherWastes),
            category,
        ),
        Dimension::End => spawn_lists::end_list(category),
        Dimension::Overworld | Dimension::Custom(_) => {
            let biome = biome.unwrap_or_else(|| world.cave_biome(cell));
            if category == category::MobCategory::Monster {
                monster_spawns::monster_list(biome)
            } else {
                spawn_lists::biome_list(biome, category)
            }
        }
    }
}

/// The list a structure at `cell` puts in place of its biome's.
pub(super) fn structure_list<W: MobWorld + ?Sized>(
    world: &W,
    category: category::MobCategory,
    dimension: Dimension,
    cell: IVec3,
    structures: &[std::sync::Arc<crate::world::temples::Built>],
) -> Option<&'static [monster_spawns::MonsterSpawn]> {
    use crate::world::temples::Kind;
    use category::MobCategory as C;
    use monster_spawns::{JavaMonster as J, e};
    const WITCH: [monster_spawns::MonsterSpawn; 1] = [e(J::Witch, 1, 1, 1)];
    const CAT: [monster_spawns::MonsterSpawn; 1] = [e(J::Known(MobKind::Cat), 1, 1, 1)];
    const GUARDIAN: [monster_spawns::MonsterSpawn; 1] = [e(J::Known(MobKind::Guardian), 1, 2, 4)];
    const PILLAGER: [monster_spawns::MonsterSpawn; 1] = [e(J::Known(MobKind::Pillager), 1, 1, 1)];
    const FORTRESS: [monster_spawns::MonsterSpawn; 5] = [
        e(J::Known(MobKind::Blaze), 10, 2, 3),
        e(J::Known(MobKind::ZombifiedPiglin), 5, 4, 4),
        e(J::Known(MobKind::WitherSkeleton), 8, 5, 5),
        e(J::Skeleton, 2, 5, 5),
        e(J::Known(MobKind::MagmaCube), 3, 4, 4),
    ];
    let dimension = dimension.shape();
    if dimension != Dimension::End {
        // `fortress.json`'s monster override holds inside a piece
        // (`BoundingBoxType.PIECE`); `NaturalSpawner.isInNetherFortressBounds`
        // also gives the list on nether bricks anywhere in the fortress's
        // whole box (v0.16 Track E).
        if category == C::Monster
            && (world.in_fortress(cell)
                || (world.block(cell - IVec3::Y) == Some(crate::world::block::Block::NETHER_BRICKS)
                    && world.in_fortress_bounds(cell)))
        {
            return Some(&FORTRESS);
        }
    }
    if dimension != Dimension::Overworld {
        return None;
    }
    // `ancient_city.json`: every category's override is empty over the
    // city's full bounding box.
    if world.in_ancient_city(cell) {
        return Some(&[]);
    }
    // Trial chambers' `spawn_overrides` empty every category inside a piece.
    if world.in_trial_chamber(cell) {
        return Some(&[]);
    }
    for b in structures {
        if !b.spawns.contains(cell) {
            continue;
        }
        match (b.kind, category) {
            (Kind::SwampHut, C::Monster) => return Some(&WITCH),
            (Kind::SwampHut, C::Creature) => return Some(&CAT),
            (Kind::Monument, C::Monster) => return Some(&GUARDIAN),
            (Kind::Monument, C::UndergroundWaterCreature | C::Axolotls) => return Some(&[]),
            (Kind::Outpost, C::Monster) => return Some(&PILLAGER),
            _ => {}
        }
    }
    None
}
