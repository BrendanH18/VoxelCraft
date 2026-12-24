//! v1.14 Track 8: what gives off which particles, how many and where,
//! against Java 26.4.1: the blocks' `animateTick`, the fluids that drip, the
//! block entities' client ticks, the bodies' own motes, and the level and
//! entity events a player's use, blow or fall sends. Each expected number
//! is from the Java method named beside it. See
//! `docs/verification/2026-12-22-v1.14-track-8-particles.md`.
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::agent::{Agent, PermissionLevel};
use voxelcraft::commands::{LevelRef, PlayerRef, Server};
use voxelcraft::entity::{Entities, MobKind, PlayerId};
use voxelcraft::inventory::Stack;
use voxelcraft::item::{Item, Tier, ToolKind};
use voxelcraft::particles::{Detail, Event, Kind, Particle, Request, Setting, System};
use voxelcraft::player::MoveInput;
use voxelcraft::rules::GameRules;
use voxelcraft::session::PlayerSession;
use voxelcraft::session::interact::UseContext;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};

/// Where the block under test stands, in an empty sky.
const P: IVec3 = IVec3::new(8, 150, 8);
const FEET: DVec3 = DVec3::new(8.5, 150.0, 5.5);

struct Game {
    world: World,
    entities: Entities,
    rules: GameRules,
    player: PlayerSession,
}

impl Game {
    fn new() -> Self {
        Self::with(ChunkData::Uniform(Block::AIR))
    }

    /// A world whose sky chunk was saved as `chunk`.
    fn with(chunk: ChunkData) -> Self {
        Self::generated(Generator::new(1), chunk)
    }

    fn nether() -> Self {
        Self::generated(Generator::for_dimension(1, Dimension::Nether), ChunkData::Uniform(Block::AIR))
    }

    fn generated(generator: Generator, chunk: ChunkData) -> Self {
        let mut saved = rustc_hash::FxHashMap::default();
        saved.insert(IVec3::new(0, 4, 0), Arc::new(chunk));
        let mut world = World::new_headless(Arc::new(generator), saved, 2);
        let loaded = |world: &World| {
            [-1, 0, 1].iter().all(|x| [-1, 0, 1].iter().all(|z| world.is_loaded(IVec3::new(x * 16, 150, z * 16))))
        };
        for _ in 0..60_000 {
            world.update(FEET);
            if loaded(&world) && world.is_block_ticking(P) {
                let player = PlayerSession::new(PlayerId::HOST, FEET);
                return Self { world, entities: Entities::new(1), rules: GameRules::default(), player };
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        panic!("world failed to load");
    }

    /// An operator's command, and what went wrong with it.
    fn run(&mut self, line: &str) -> Vec<String> {
        let players = vec![PlayerRef { name: "Ada".into(), selected: 0, session: &mut self.player }];
        let (world, entities) = (&mut self.world, &mut self.entities);
        let dimension = world.generator.dimension;
        let levels = vec![LevelRef { dimension, world, entities }];
        let mut server = Server::new(players, dimension, levels, &self.rules, 7);
        server.run(0, PermissionLevel::Owners, line).errors
    }

    #[track_caller]
    fn ok(&mut self, line: &str) {
        assert_eq!(self.run(line), Vec::<String>::new(), "{line}");
    }

    /// Java's block state at `offset` from the tested cell.
    #[track_caller]
    fn put(&mut self, offset: IVec3, state: &str) {
        let p = P + offset;
        let errors = self.run(&format!("setblock {} {} {} {state}", p.x, p.y, p.z));
        // As Java says when it is that block already.
        assert!(errors.is_empty() || errors == ["Could not set the block"], "{state}: {errors:?}");
    }

    /// Everything the world and its entities asked for since the last look.
    fn asked(&mut self) -> Vec<Request> {
        self.world.particles.drain().chain(self.entities.particles.drain()).collect()
    }

    fn events(&mut self) -> Vec<(Event, u32)> {
        let asked = self.asked().into_iter();
        asked
            .filter_map(|r| if let Request::Event { event, data, .. } = r { Some((event, data)) } else { None })
            .collect()
    }

    /// Looks at `at` from three blocks north of it, `stack` in hand, and
    /// uses it, whether or not anything comes of it.
    fn use_on(&mut self, at: DVec3, stack: Option<Stack>) {
        let way = (at - self.player.player.eye()).normalize();
        self.player.player.yaw = way.z.atan2(way.x) as f32;
        self.player.player.pitch = way.y.asin() as f32;
        self.player.inventory.slots[0] = stack;
        let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
        let _ = self.player.use_held(0, &mut self.world, &mut self.entities, &ctx);
    }
}

/// `n` animate ticks of the cell at `offset`, and what each gave off.
fn animated(g: &Game, offset: IVec3, n: usize, setting: Setting) -> Vec<Particle> {
    let mut system = System::new(8);
    let mut out = Vec::new();
    for _ in 0..n {
        system.animate_block(&g.world, P + offset, setting);
        out.extend(system.pool.iter().copied());
        system.clear();
    }
    out
}

/// What a request makes in the world as it is.
fn made(g: &Game, requests: &[Request], setting: Setting) -> Vec<Particle> {
    let mut system = System::new(9);
    for r in requests {
        system.request(*r, setting, &g.world);
    }
    system.pool.iter().copied().collect()
}

fn of(particles: &[Particle], kind: Kind) -> Vec<Particle> {
    particles.iter().filter(|p| p.style == kind).copied().collect()
}

const TICKS: usize = 6000;

/// Java's `animateTick` of each block here: the particle, how many a tick on
/// average, and the box they start in, from the block's corner.
#[test]
fn blocks_give_off_javas_particles_where_java_does() {
    type Row = (&'static str, Kind, f64, [f64; 3], [f64; 3]);
    let sixteenth = 1.0 / 16.0;
    let rows: &[Row] = &[
        // `FurnaceBlock.animateTick`: at 0.52 out, 0.6 wide and 6/16 high;
        // `FlameParticle` moves its start by up to 0.05.
        ("furnace[facing=north,lit=true]", Kind::Smoke, 1.0, [0.2, 0.0, -0.02], [0.8, 0.375, -0.02]),
        ("furnace[facing=north,lit=true]", Kind::Flame, 1.0, [0.15, -0.05, -0.07], [0.85, 0.425, 0.03]),
        ("furnace[facing=east,lit=true]", Kind::Flame, 1.0, [0.97, -0.05, 0.15], [1.07, 0.425, 0.85]),
        // `BlastFurnaceBlock`: 9/16 high, and no flame.
        ("blast_furnace[facing=south,lit=true]", Kind::Smoke, 1.0, [0.2, 0.0, 1.02], [0.8, 0.5625, 1.02]),
        ("blast_furnace[facing=south,lit=true]", Kind::Flame, 0.0, [0.0; 3], [0.0; 3]),
        // `SmokerBlock`: out of the top.
        ("smoker[facing=north,lit=true]", Kind::Smoke, 1.0, [0.5, 1.1, 0.5], [0.5, 1.1, 0.5]),
        ("furnace[facing=north,lit=false]", Kind::Smoke, 0.0, [0.0; 3], [0.0; 3]),
        // `BrewingStandBlock`.
        ("brewing_stand", Kind::Smoke, 1.0, [0.4, 0.7, 0.4], [0.6, 1.0, 0.6]),
        // `EnderChestBlock`: three, a quarter out from the middle.
        ("ender_chest", Kind::Portal, 3.0, [0.25, 0.0, 0.25], [0.75, 1.0, 0.75]),
        // `RedstoneTorchBlock` and `RedstoneWallTorchBlock`: within a tenth
        // of the flame, 0.27 to the wall and 0.22 up on one.
        ("redstone_torch", Kind::Dust, 1.0, [0.4, 0.6, 0.4], [0.6, 0.8, 0.6]),
        ("redstone_torch[lit=false]", Kind::Dust, 0.0, [0.0; 3], [0.0; 3]),
        // `RepeaterBlock`: over either of its torches, 5/16 and 5/16 off the
        // middle at a delay of 3.
        ("repeater[facing=west,delay=3,powered=true]", Kind::Dust, 1.0, [0.0875, 0.3, 0.4], [0.9125, 0.5, 0.6]),
        ("repeater[facing=west,delay=3,powered=false]", Kind::Dust, 0.0, [0.0; 3], [0.0; 3]),
        // `LeverBlock`: a quarter of the time by the handle.
        ("lever[face=floor,facing=north,powered=true]", Kind::Dust, 0.25, [0.5, 0.3, 0.6], [0.5, 0.3, 0.6]),
        ("lever[face=floor,facing=north,powered=false]", Kind::Dust, 0.0, [0.0; 3], [0.0; 3]),
        // `RedStoneOreBlock.spawnParticles`: each open side (not the
        // top, under stone here), 1/16 off it.
        ("redstone_ore[lit=true]", Kind::Dust, 5.0, [-sixteenth; 3], [1.0 + sixteenth; 3]),
        ("deepslate_redstone_ore[lit=true]", Kind::Dust, 5.0, [-sixteenth; 3], [1.0 + sixteenth; 3]),
        ("redstone_ore[lit=false]", Kind::Dust, 0.0, [0.0; 3], [0.0; 3]),
        // `ComparatorBlock` has no `animateTick`.
        ("comparator[powered=true]", Kind::Dust, 0.0, [0.0; 3], [0.0; 3]),
        // `TorchBlock` with `COPPER_FIRE_FLAME`.
        ("copper_torch", Kind::Smoke, 1.0, [0.5, 0.7, 0.5], [0.5, 0.7, 0.5]),
        ("copper_torch", Kind::CopperFlame, 1.0, [0.45, 0.65, 0.45], [0.55, 0.75, 0.55]),
        // `CampfireBlock`: lava one time in five, never from soul fire.
        ("campfire[lit=true]", Kind::Lava, 0.2, [0.5; 3], [0.5; 3]),
        ("campfire[lit=false]", Kind::Lava, 0.0, [0.0; 3], [0.0; 3]),
        ("soul_campfire[lit=true]", Kind::Lava, 0.0, [0.0; 3], [0.0; 3]),
        // `CryingObsidianBlock`: one in five, if not the top of six sides.
        ("crying_obsidian", Kind::ObsidianTear, 1.0 / 6.0, [-0.1; 3], [1.1, 1.0, 1.1]),
        // `RespawnAnchorBlock`: every tick with a charge.
        ("respawn_anchor[charges=1]", Kind::ReversePortal, 1.0, [0.0, 1.0, 0.0], [1.0, 1.0, 1.0]),
        ("respawn_anchor[charges=0]", Kind::ReversePortal, 0.0, [0.0; 3], [0.0; 3]),
        // `SporeBlossomBlock`: one from it and fourteen about it, an
        // eighth lower (`SuspendedParticle`).
        ("spore_blossom", Kind::SporeFall, 1.0, [0.0, 0.7, 0.0], [1.0, 0.7, 1.0]),
        ("spore_blossom", Kind::SporeAir, 14.0, [-10.0, -9.125, -10.0], [11.0, 0.875, 11.0]),
        // `MyceliumBlock`: one in ten.
        ("mycelium", Kind::Mycelium, 0.1, [0.0, 1.1, 0.0], [1.0, 1.1, 1.0]),
        // `WitherRoseBlock`: three halves.
        ("wither_rose", Kind::Smoke, 1.5, [0.0, -0.5, 0.0], [1.2, 0.5, 1.2]),
        // `WetSpongeBlock`: five sides of six.
        ("wet_sponge", Kind::WaterDrip, 5.0 / 6.0, [0.0, -0.05, 0.0], [1.0, 0.8, 1.0]),
        ("sponge", Kind::WaterDrip, 0.0, [0.0; 3], [0.0; 3]),
        // `SculkSensorBlock`: the four sides of six, 0.6 out.
        (
            "sculk_sensor[sculk_sensor_phase=active,power=5]",
            Kind::DustTransition,
            4.0 / 6.0,
            [-0.1, 0.25, -0.1],
            [1.1, 0.25, 1.1],
        ),
        ("sculk_sensor[sculk_sensor_phase=inactive]", Kind::DustTransition, 0.0, [0.0; 3], [0.0; 3]),
        // `DriedGhastBlock`: one in six.
        ("dried_ghast[waterlogged=false]", Kind::WhiteSmoke, 1.0 / 6.0, [0.5; 3], [0.5; 3]),
        // `FallingBlock` and `BrushableBlock` over air: one in sixteen.
        ("gravel", Kind::FallingDust, sixteenth, [0.0, -0.05, 0.0], [1.0, -0.05, 1.0]),
        ("red_concrete_powder", Kind::FallingDust, sixteenth, [0.0, -0.05, 0.0], [1.0, -0.05, 1.0]),
        ("suspicious_sand", Kind::FallingDust, sixteenth, [0.0, -0.05, 0.0], [1.0, -0.05, 1.0]),
        ("stone", Kind::FallingDust, 0.0, [0.0; 3], [0.0; 3]),
    ];
    let mut g = Game::new();
    let mut wrong = Vec::new();
    // What the blossom hangs from.
    g.put(IVec3::Y, "stone");
    for &(state, kind, mean, lo, hi) in rows {
        // Without the update that would make gravel fall.
        let placed = g.run(&format!("setblock {} {} {} {state} strict", P.x, P.y, P.z));
        assert!(placed.is_empty() || placed == ["Could not set the block"], "{state}: {placed:?}");
        let all = animated(&g, IVec3::ZERO, TICKS, Setting::All);
        let seen = of(&all, kind);
        let got = seen.len() as f64 / TICKS as f64;
        // Six standard deviations of that many throws.
        if (got - mean).abs() > 6.0 * (mean / TICKS as f64).sqrt() {
            wrong.push(format!("{state}: {got} {kind:?} a tick, not {mean}"));
        }
        let (lo, hi) = (DVec3::from_array(lo) - 1e-6, DVec3::from_array(hi) + 1e-6);
        let off = seen.iter().map(|p| p.pos - P.as_dvec3()).find(|p| !(p.cmpge(lo).all() && p.cmple(hi).all()));
        if let Some(at) = off {
            wrong.push(format!("{state}: {kind:?} at {at}"));
        }
        // Minimal shows none of them.
        assert!(animated(&g, IVec3::ZERO, 200, Setting::Minimal).is_empty(), "{state} on Minimal");
        g.put(IVec3::ZERO, "air");
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// `Particle.move`: what starts against the block that gave it off stays by
/// it: smoke climbs in front of a furnace, dust hangs round the ore.
#[test]
fn what_a_block_gives_off_stays_beside_it() {
    let mut g = Game::new();
    for x in -1..=1 {
        for z in -1..=1 {
            g.put(IVec3::new(x, -1, z), "stone");
        }
    }
    for (state, kind) in [
        ("furnace[facing=north,lit=true]", Kind::Smoke),
        ("blast_furnace[facing=west,lit=true]", Kind::Smoke),
        ("redstone_ore[lit=true]", Kind::Dust),
    ] {
        g.put(IVec3::ZERO, state);
        let mut system = System::new(8);
        for _ in 0..200 {
            system.animate_block(&g.world, P, Setting::All);
        }
        let starts = of(&system.pool.iter().copied().collect::<Vec<_>>(), kind);
        for _ in 0..6 {
            system.tick(&g.world, Setting::All);
        }
        let after = of(&system.pool.iter().copied().collect::<Vec<_>>(), kind);
        assert_eq!(after.len(), starts.len(), "{state}: none is gone before its eighth tick");
        // It drifts at most 0.018 a tick to a side, into the block too.
        for p in &after {
            let (up, off) = (p.pos.y - p.origin.y, (p.pos - P.as_dvec3() - DVec3::splat(0.5)).abs());
            assert!((-0.1..0.4).contains(&up), "{state}: {} to {}", p.origin, p.pos);
            assert!(p.pos.y >= f64::from(P.y) - 0.1 && off.max_element() > 0.4, "{state}: {}", p.pos);
        }
    }
}

/// The wall forms hold their flame out from the wall.
#[test]
fn wall_torches_give_off_their_particles_at_the_flame() {
    let mut g = Game::new();
    g.put(IVec3::Z, "stone");
    for (state, kind) in [
        ("redstone_wall_torch[facing=north,lit=true]", Kind::Dust),
        ("copper_wall_torch[facing=north]", Kind::CopperFlame),
    ] {
        g.put(IVec3::ZERO, state);
        let seen = of(&animated(&g, IVec3::ZERO, 200, Setting::All), kind);
        assert_eq!(seen.len(), 200, "{state}");
        let middle = seen.iter().map(|p| p.pos - P.as_dvec3()).sum::<DVec3>() / 200.0;
        assert!((middle - DVec3::new(0.5, 0.92, 0.77)).abs().max_element() < 0.03, "{state}: {middle}");
    }
}

/// `RedstoneWireBlock.animateTick`: a fifth of a mote for each block of arm,
/// in the wire's own shade; none without power.
#[test]
fn powered_wire_gives_off_dust_in_its_own_shade() {
    let mut g = Game::new();
    for x in -1..=1 {
        g.put(IVec3::new(x, -1, 0), "stone");
        g.put(IVec3::new(x, 0, 0), "redstone_wire");
    }
    let dust = |g: &Game| animated(g, IVec3::ZERO, 20_000, Setting::All);
    assert!(dust(&g).is_empty(), "no power, no dust");
    g.put(IVec3::new(-2, 0, 0), "redstone_block");
    for _ in 0..4 {
        g.world.tick_redstone();
    }
    let seen = dust(&g);
    // Two arms of half a block and two sides of 0.3.
    let mean = seen.len() as f64 / 20_000.0;
    assert!((mean - 0.2 * (0.5 + 0.5 + 0.3 + 0.3)).abs() < 0.025, "{mean}");
    let y = f64::from(P.y) + 0.0625;
    assert!(seen.iter().all(|p| p.style == Kind::Dust && (p.pos.y - y).abs() < 1e-6));
    // `RedStoneWireBlock.COLORS[14]`: red 14/15 × 0.6 + 0.4, green 0.11,
    // no blue; each mote 0.48 to 1 as bright.
    for p in &seen {
        let [r, g, b, _] = p.color;
        assert!((0.45..=0.961).contains(&r) && g < 0.12 && b == 0.0, "{:?}", p.color);
    }
}

/// `ClientLevel.trySpawnDripParticles`: one tick in ten a fluid comes
/// through one block of ceiling, but not through two, nor through glass.
#[test]
fn fluids_drip_through_one_block_of_ceiling() {
    let mut g = Game::new();
    let ceiling = IVec3::NEG_Y;
    for (fluid, drop) in [("water", Kind::WaterDrip), ("lava", Kind::LavaDrip)] {
        g.put(IVec3::ZERO, fluid);
        g.put(ceiling, "stone");
        let seen = of(&animated(&g, IVec3::ZERO, TICKS, Setting::All), drop);
        let mean = seen.len() as f64 / TICKS as f64;
        assert!((mean - 0.1).abs() < 0.025, "{fluid}: {mean}");
        let y = f64::from(P.y) - 1.05;
        assert!(seen.iter().all(|p| (p.pos.y - y).abs() < 1e-6), "just under the ceiling");
        // `#impermeable`, and a second layer.
        g.put(ceiling, "glass");
        assert!(of(&animated(&g, IVec3::ZERO, 1000, Setting::All), drop).is_empty(), "{fluid} through glass");
        g.put(ceiling, "stone");
        g.put(ceiling * 2, "stone");
        assert!(of(&animated(&g, IVec3::ZERO, 1000, Setting::All), drop).is_empty(), "{fluid} through two");
        g.put(ceiling * 2, "air");
    }
    // `WaterFluid.Source.animateTick`: a speck one tick in ten.
    g.put(IVec3::ZERO, "water");
    let specks = of(&animated(&g, IVec3::ZERO, TICKS, Setting::All), Kind::Underwater).len() as f64 / TICKS as f64;
    assert!((specks - 0.1).abs() < 0.025, "{specks}");
}

/// A drop is one particle through Java's three (`DripParticle`): it hangs
/// 40 ticks, falls and splashes.
#[test]
fn a_drop_hangs_falls_and_splashes() {
    let mut g = Game::new();
    g.put(IVec3::NEG_Y * 4, "stone");
    let mut system = System::new(4);
    let from = P.as_dvec3() + DVec3::new(0.5, -1.05, 0.5);
    system.request(
        Request::Burst(voxelcraft::particles::Burst::new(Kind::DrippingWater, from, 1)),
        Setting::All,
        &g.world,
    );
    let mut hung = 0;
    let mut styles = Vec::new();
    for _ in 0..120 {
        system.tick(&g.world, Setting::All);
        for p in system.pool.iter() {
            hung += usize::from(p.style == Kind::WaterDrip && p.pos.y > from.y - 0.05 * f64::from(p.age));
            if styles.last() != Some(&p.style) {
                styles.push(p.style);
            }
        }
    }
    assert_eq!(styles, [Kind::WaterDrip, Kind::Splash]);
    assert!((38..=48).contains(&hung), "{hung}");
}

/// `CampfireSmokeParticle`: 80 to 129 ticks up from a campfire, 280 to 329
/// over a hay bale (`SIGNAL_FIRE`), made at any distance and on Minimal.
#[test]
fn a_campfire_over_hay_smokes_three_times_as_high() {
    let mut g = Game::new();
    for (below, kind, lifetime) in
        [("stone", Kind::CampfireSmoke, 80..=129), ("hay_block", Kind::SignalSmoke, 280..=329)]
    {
        g.put(IVec3::NEG_Y, below);
        // Placed by hand, so the hay under it counts.
        g.put(IVec3::ZERO, "air");
        g.use_on(P.as_dvec3() + DVec3::new(0.5, -0.01, 0.5), Item::from_name("campfire").map(|i| Stack::new(i, 1)));
        assert!(g.world.get_block(P).is_some_and(|b| b != Block::AIR), "placed");
        let mut system = System::new(3);
        for _ in 0..1000 {
            system.block_entities(&g.world, &[FEET + DVec3::X * 90.0], Setting::Minimal);
        }
        let smoke: Vec<Particle> = system.pool.iter().copied().collect();
        // 11 ticks in 100, two or three each.
        assert!((200..350).contains(&smoke.len()), "{}", smoke.len());
        assert!(smoke.iter().all(|p| p.style == kind && lifetime.contains(&p.lifetime)), "{kind:?}");
    }
    // Put out, it stops.
    g.use_on(P.as_dvec3() + DVec3::new(0.5, 0.2, 0.4), Some(Stack::new(Item::tool(ToolKind::Shovel, Tier::Iron), 1)));
    assert_eq!(g.events(), [(Event::CampfireDowse, 1)]);
    let mut system = System::new(3);
    for _ in 0..200 {
        system.block_entities(&g.world, &[FEET], Setting::All);
    }
    assert_eq!(system.pool.iter().count(), 0);
}

/// The blocks with a client tick are found again when a save loads, with
/// no scan of the world as it plays.
#[test]
fn a_saved_campfire_and_spawner_smoke_again_after_a_reload() {
    let mut g = Game::new();
    g.put(IVec3::ZERO, "campfire[lit=true]");
    g.put(IVec3::X * 3, "spawner");
    assert!(g.world.set_spawner(P + IVec3::X * 3, voxelcraft::entity::MobKind::Zombie));
    let cages = g.world.spawners_to_string();
    g.put(IVec3::X * -3, "vault[vault_state=active]");
    g.put(IVec3::Z * 3, "trial_spawner[trial_spawner_state=active]");
    let chunk = g.world.modified_chunks().into_iter().find(|(p, _)| *p == IVec3::new(0, 4, 0)).unwrap().1;
    let mut g = Game::with(ChunkData::clone(&chunk));
    g.world.load_spawners(&cages);
    let mut ticking: Vec<IVec3> = g.world.client_ticking().map(|p| p - P).filter(|p| p.y == 0).collect();
    ticking.sort_by_key(|p| (p.x, p.z));
    assert_eq!(ticking, [IVec3::X * -3, IVec3::ZERO, IVec3::Z * 3, IVec3::X * 3]);
    let mut system = System::new(3);
    g.world.tick_cages(|cage| cage.distance(FEET) < 16.0);
    for _ in 0..100 {
        system.block_entities(&g.world, &[FEET], Setting::All);
    }
    let seen: Vec<Particle> = system.pool.iter().copied().collect();
    // `BaseSpawner.clientTick` and `TrialSpawnerState.ACTIVE`: smoke and a
    // flame each tick.
    assert_eq!(of(&seen, Kind::Flame).len(), 200);
    assert!(!of(&seen, Kind::CampfireSmoke).is_empty());
    // A spawner needs a player within 16 blocks and none show past 32.
    let mut system = System::new(3);
    g.world.tick_cages(|_| false);
    for _ in 0..100 {
        system.block_entities(&g.world, &[FEET + DVec3::X * 40.0], Setting::All);
    }
    let far: Vec<Particle> = system.pool.iter().copied().collect();
    assert!(of(&far, Kind::Flame).is_empty() && !of(&far, Kind::CampfireSmoke).is_empty());
}

/// Honeycomb, an axe and the block each send their own level event (3003,
/// 3004, 3005), and each shows its own particle on all six faces
/// (`ParticleUtils.spawnParticlesOnBlockFaces(UniformInt.of(3, 5))`).
#[test]
fn waxing_and_scraping_copper_spark_in_their_own_colours() {
    let mut g = Game::new();
    let axe = Stack::new(Item::tool(ToolKind::Axe, Tier::Iron), 1);
    let honeycomb = Stack::new(Item::from_name("honeycomb").unwrap(), 1);
    let middle = P.as_dvec3() + DVec3::splat(0.5);
    g.put(IVec3::ZERO, "exposed_copper");
    g.asked();
    for (stack, event, kind) in
        [(honeycomb, Event::WaxOn, Kind::WaxOn), (axe, Event::WaxOff, Kind::WaxOff), (axe, Event::Scrape, Kind::Scrape)]
    {
        g.use_on(middle, Some(stack));
        let asked = g.asked();
        let events: Vec<_> =
            asked.iter().filter(|r| matches!(r, Request::Event { event: e, .. } if *e == event)).collect();
        assert_eq!(events.len(), 1, "{event:?}: {asked:?}");
        let seen = of(&made(&g, &asked, Setting::All), kind);
        assert!((18..=30).contains(&seen.len()), "{kind:?}: {}", seen.len());
        for p in &seen {
            let off = (p.pos - middle).abs();
            assert!((off.max_element() - 0.55).abs() < 1e-6, "on a face: {off}");
        }
        // `overrideLimiter` is true for all three: Minimal keeps them.
        assert!(!of(&made(&g, &asked, Setting::Minimal), kind).is_empty(), "{kind:?} on Minimal");
    }
}

/// `LeverBlock.useWithoutItem`: a full-sized mote as it goes on, none as it
/// goes off. `RedStoneOreBlock.useItemOn`: dust from each open side.
#[test]
fn levers_and_redstone_ore_dust_when_a_player_uses_them() {
    let mut g = Game::new();
    g.put(IVec3::NEG_Y, "stone");
    g.put(IVec3::ZERO, "lever[face=floor,facing=north]");
    g.asked();
    let handle = P.as_dvec3() + DVec3::new(0.5, 0.2, 0.5);
    g.use_on(handle, None);
    let on = g.asked();
    let seen = of(&made(&g, &on, Setting::All), Kind::Dust);
    assert_eq!(seen.len(), 1);
    assert!((seen[0].pos - P.as_dvec3() - DVec3::new(0.5, 0.3, 0.6)).length() < 1e-6);
    g.use_on(handle, None);
    assert_eq!(g.events(), []);
    g.put(IVec3::ZERO, "redstone_ore");
    g.asked();
    g.use_on(P.as_dvec3() + DVec3::splat(0.5), None);
    let asked = g.asked();
    // Its underside is on the stone.
    assert_eq!(of(&made(&g, &asked, Setting::All), Kind::Dust).len(), 5);
}

/// `DecoratedPotBlock.useItemOn`: seven dust plumes 1.2 up as something
/// goes in, and none for what doesn't fit.
#[test]
fn a_decorated_pot_puffs_as_an_item_goes_in() {
    let mut g = Game::new();
    g.put(IVec3::ZERO, "decorated_pot");
    g.asked();
    let middle = P.as_dvec3() + DVec3::splat(0.5);
    g.use_on(middle, Some(Stack::new(Item::DIAMOND, 1)));
    let asked = g.asked();
    let seen = of(&made(&g, &asked, Setting::All), Kind::DustPlume);
    assert_eq!(seen.len(), 7);
    assert!(seen.iter().all(|p| (p.origin - P.as_dvec3() - DVec3::new(0.5, 1.2, 0.5)).length() < 1e-6));
    g.use_on(middle, Some(Stack::new(Item::STICK, 1)));
    let asked = g.asked();
    assert!(of(&made(&g, &asked, Setting::All), Kind::DustPlume).is_empty());
}

/// A dispenser's level event 2000 smokes out of its mouth
/// (`shootParticles`: ten, 0.61 out), and a crafter's 2010 is white.
#[test]
fn a_dispenser_smokes_out_of_the_side_it_faces() {
    let mut g = Game::new();
    g.put(IVec3::ZERO, "dispenser[facing=north]");
    g.ok(&format!("item replace block {} {} {} container.0 with arrow 4", P.x, P.y, P.z));
    g.put(IVec3::X, "redstone_block");
    g.asked();
    let mut asked = Vec::new();
    for _ in 0..8 {
        g.world.tick_redstone();
        asked.extend(g.asked());
    }
    let sent: Vec<_> = asked
        .iter()
        .filter_map(|r| if let Request::Event { event: Event::Dispense, data, .. } = r { Some(*data) } else { None })
        .collect();
    // `Direction.NORTH` is ordinal 2.
    assert_eq!(sent, [2]);
    let seen = of(&made(&g, &asked, Setting::All), Kind::Smoke);
    assert_eq!(seen.len(), 10);
    for p in &seen {
        let off = p.origin - P.as_dvec3() - DVec3::splat(0.5);
        assert!((off.z + 0.61).abs() < 0.26 && p.velocity.z < 0.0, "{off} {}", p.velocity);
    }
}

/// An agent dropped from `height` over `floor`, ticked until it lies there,
/// and the block dust its landing asked for.
fn landed(g: &mut Game, floor: &str, height: f64) -> Vec<(Block, u16)> {
    for x in -1..=1 {
        for z in -1..=1 {
            g.put(IVec3::new(x, -2, z), "stone");
            g.put(IVec3::new(x, -1, z), floor);
        }
    }
    g.asked();
    let mut agent = Agent::new(P.as_dvec3() + DVec3::new(0.5, height, 0.5));
    let mut out = Vec::new();
    for _ in 0..60 {
        agent.tick(&mut g.world, &mut g.entities);
        out.extend(g.asked().into_iter().filter_map(|r| match r {
            Request::Blocks { block, count, .. } => Some((block, count)),
            _ => None,
        }));
    }
    out
}

/// `LivingEntity.checkFallDamage`: 150 × min(0.2 + power / 15, 2.5) crumbs
/// of the block, the power the blocks past the three fallen safely.
#[test]
fn a_hard_landing_kicks_up_the_block_landed_on() {
    let mut g = Game::new();
    let stone = Block::STONE;
    // Nine blocks: a power of 6.
    assert_eq!(landed(&mut g, "stone", 9.0), [(stone, 90)]);
    // Three are safe.
    assert_eq!(landed(&mut g, "stone", 3.0), []);
    // Java's cap: 2.5 × 150 past 34 blocks. In water nothing lands.
    assert_eq!(landed(&mut g, "water", 5.0), []);
    let crumbs = made(
        &g,
        &[Request::Blocks { pos: FEET, block: stone, count: 90, spread: DVec3::ZERO, speed: 0.15 }],
        Setting::All,
    );
    assert_eq!(crumbs.len(), 90);
}

/// `Player.damageStatsAndHearts`: half as many hearts as the blow took,
/// from the middle of what it hit; none for two points or less.
#[test]
fn a_strong_blow_throws_dark_hearts() {
    let mut g = Game::new();
    for x in -2..=2 {
        for z in -3..=2 {
            g.put(IVec3::new(x, -1, z), "stone");
        }
    }
    let cow = P.as_dvec3() + DVec3::new(0.5, 0.0, 0.0);
    let mut hearts = |weapon: Option<Stack>| {
        g.entities.mobs.clear();
        g.entities.spawn(MobKind::Cow, cow);
        g.asked();
        let way = (cow + DVec3::Y * 0.8 - g.player.player.eye()).normalize();
        g.player.player.yaw = way.z.atan2(way.x) as f32;
        g.player.player.pitch = way.y.asin() as f32;
        g.player.player.on_ground = true;
        g.player.inventory.slots[0] = weapon;
        for _ in 0..40 {
            g.player.tick_attack_strength(0);
        }
        let hit = g.player.attack(0, &g.world, &mut g.entities, false).unwrap();
        assert!(matches!(hit, voxelcraft::session::combat::Outcome::Hit { .. }), "{hit:?}");
        let asked = g.asked();
        of(&made(&g, &asked, Setting::All), Kind::DamageIndicator).len()
    };
    // A diamond sword takes 7: `(int)(7 × 0.5)`.
    assert_eq!(hearts(Some(Stack::new(Item::tool(ToolKind::Sword, Tier::Diamond), 1))), 3);
    assert_eq!(hearts(None), 0, "a fist takes 1");
}

/// Entity event 67: eight bubbles each time breath runs out.
#[test]
fn drowning_gives_off_bubbles() {
    let mut g = Game::new();
    for y in 0..4 {
        for (x, z) in [(-1, 0), (1, 0), (0, -1), (0, 1), (0, 0)] {
            g.put(IVec3::new(x, y, z), if (x, z) == (0, 0) { "water" } else { "stone" });
        }
    }
    g.put(IVec3::NEG_Y, "stone");
    let mut agent = Agent::new(P.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
    g.asked();
    let mut drowned = 0;
    // 300 ticks of breath, 20 more, then every 20 again.
    for _ in 0..345 {
        agent.tick(&mut g.world, &mut g.entities);
        let asked = g.asked();
        let now: Vec<Request> =
            asked.into_iter().filter(|r| matches!(r, Request::Event { event: Event::Drown, .. })).collect();
        if !now.is_empty() {
            drowned += 1;
            assert_eq!(of(&made(&g, &now, Setting::All), Kind::Bubble).len(), 8);
        }
    }
    assert_eq!(drowned, 2);
}

/// `Entity.spawnSprintParticle`: a crumb a tick of the block underfoot,
/// thrown up behind; none sneaking, riding, or wading.
#[test]
fn a_sprinting_player_kicks_up_the_ground() {
    let mut g = Game::new();
    g.put(IVec3::NEG_Y, "grass_block");
    let player = &mut g.player.player;
    player.pos = P.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    player.sprinting = true;
    let run = DVec3::X * 0.28;
    let mut system = System::new(2);
    for _ in 0..20 {
        system.player_motes(&g.world, player, run, Setting::All);
    }
    assert_eq!(system.pool.iter().count(), 20);
    for p in system.pool.iter() {
        let off = p.origin - P.as_dvec3();
        assert!(p.style == Kind::Smoke || (off.y - 0.1).abs() < 1.0, "{off}");
        assert!(p.velocity.x < 0.0 && p.velocity.y > 0.0, "back and up: {}", p.velocity);
    }
    // The setting thins them: a third fewer, then none.
    let mut fewer = System::new(2);
    for _ in 0..300 {
        fewer.player_motes(&g.world, player, run, Setting::Decreased);
    }
    assert!((160..240).contains(&fewer.pool.iter().count()), "{}", fewer.pool.iter().count());
    let mut none = System::new(2);
    none.player_motes(&g.world, player, run, Setting::Minimal);
    player.crouching = true;
    none.player_motes(&g.world, player, run, Setting::All);
    player.crouching = false;
    player.sprinting = false;
    none.player_motes(&g.world, player, run, Setting::All);
    assert_eq!(none.pool.iter().count(), 0);
}

/// `Entity.spawnSprintParticle`: of the block that holds a player up
/// (`mainSupportingBlockPos`), also over its edge, and within its sides;
/// `LocalPlayer.canSpawnSprintParticle`: not in creative flight.
#[test]
fn a_sprint_along_an_edge_kicks_up_the_block_that_holds() {
    let mut g = Game::new();
    g.put(IVec3::NEG_Y, "grass_block");
    let player = &mut g.player.player;
    player.pos = P.as_dvec3() + DVec3::new(1.2, 0.05, 0.5);
    for _ in 0..5 {
        player.tick(MoveInput::default(), &g.world);
    }
    assert!(player.on_ground && player.pos.x.floor() as i32 == P.x + 1, "{}", player.pos);
    player.sprinting = true;
    let mut system = System::new(2);
    for _ in 0..40 {
        system.player_motes(&g.world, player, DVec3::Z * 0.28, Setting::All);
    }
    let dust: Vec<Particle> = system.pool.iter().copied().collect();
    assert_eq!(dust.len(), 40);
    for p in &dust {
        assert!((P.x as f64..=P.x as f64 + 1.0).contains(&p.origin.x), "{}", p.origin);
    }
    system.clear();
    player.flying = true;
    system.player_motes(&g.world, player, DVec3::Z * 0.28, Setting::All);
    assert_eq!(system.pool.iter().count(), 0);
}

/// `RedStoneOreBlock.stepOn`, `PowderSnowBlock.entityInside` and
/// `Entity.sendBubbleColumnParticles` under and round a player.
#[test]
fn walking_on_ore_wading_snow_and_surfacing_show() {
    let mut g = Game::new();
    g.put(IVec3::NEG_Y, "redstone_ore");
    let feet = P.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    g.player.player.pos = feet;
    g.player.player.on_ground = true;
    let mut system = System::new(2);
    system.stepping(&g.world, &g.player.player, Setting::All);
    assert_eq!(system.pool.iter().filter(|p| p.style == Kind::Dust).count(), 6);
    // `isSteppingCarefully`.
    g.player.player.crouching = true;
    system.clear();
    system.stepping(&g.world, &g.player.player, Setting::All);
    assert_eq!(system.pool.iter().count(), 0);
    g.player.player.crouching = false;
    // Half the ticks for each cell of powder snow it stands in.
    g.put(IVec3::ZERO, "powder_snow");
    g.put(IVec3::Y, "powder_snow");
    for _ in 0..400 {
        system.player_motes(&g.world, &g.player.player, DVec3::X * 0.05, Setting::All);
    }
    let flakes: Vec<Particle> = system.pool.iter().copied().collect();
    assert!((320..480).contains(&flakes.len()) && flakes.iter().all(|p| p.style == Kind::Snowflake));
    system.clear();
    system.player_motes(&g.world, &g.player.player, DVec3::ZERO, Setting::All);
    assert_eq!(system.pool.iter().count(), 0, "only on the move");
    // At the top of a bubble column, two splashes and two bubbles a tick.
    g.put(IVec3::ZERO, "bubble_column[drag=false]");
    g.put(IVec3::Y, "air");
    system.player_motes(&g.world, &g.player.player, DVec3::ZERO, Setting::All);
    let spray: Vec<Kind> = system.pool.iter().map(|p| p.style).collect();
    assert_eq!(spray, [Kind::Splash, Kind::Bubble, Kind::Splash, Kind::Bubble]);
}

/// `/particle dust` and `dust_color_transition` with Java's options
/// (`DustParticleOptions`: a colour as an integer or three numbers, a scale
/// from 0.01 to 4), and the types this version adds by name.
#[test]
fn the_particle_command_takes_dusts_options() {
    let mut g = Game::new();
    g.asked();
    let sent = |g: &mut Game, line: &str| -> Vec<Particle> {
        g.ok(line);
        let asked = g.asked();
        made(g, &asked, Setting::All)
    };
    let blue = sent(&mut g, "particle dust{color:[0.0,0.0,1.0],scale:2.0} 8.5 151 8.5 0 0 0 0 5");
    assert_eq!(blue.len(), 5);
    for p in &blue {
        assert_eq!(p.style, Kind::Dust);
        assert!(p.color[2] > 0.4 && p.color[0] < 0.01, "{:?}", p.color);
        // `0.75 × scale` of a quad 0.1 to 0.2 across half.
        assert!((0.15 - 1e-6..=0.3 + 1e-6).contains(&p.size), "{}", p.size);
    }
    let number = sent(&mut g, "particle dust{color:255,scale:1} 8.5 151 8.5 0 0 0 0 1");
    assert!(number[0].color[2] > 0.4 && number[0].color[0] < 0.01);
    let turning = sent(
        &mut g,
        "particle dust_color_transition{from_color:[1.0,0.0,0.0],to_color:[0.0,1.0,0.0],scale:1.0} 8.5 151 8.5 0 0 0 0 1",
    );
    assert_eq!(turning[0].style, Kind::DustTransition);
    assert!(turning[0].fade_to.is_some_and(|to| to[1] > 0.4 && to[0] < 0.01));
    // `ColorParticleOption`: 0xAARRGGBB.
    let motes = sent(&mut g, "particle entity_effect{color:-16711936} 8.5 151 8.5 0 0 0 0 1");
    assert_eq!((motes[0].style, motes[0].color), (Kind::Effect, [0.0, 1.0, 0.0, 1.0]));
    for (name, kind) in [
        ("electric_spark", Kind::ElectricSpark),
        ("wax_on", Kind::WaxOn),
        ("sonic_boom", Kind::SonicBoom),
        ("campfire_signal_smoke", Kind::SignalSmoke),
        ("cloud", Kind::Cloud),
        ("glow", Kind::Glow),
        ("damage_indicator", Kind::DamageIndicator),
        ("witch", Kind::Witch),
        ("sculk_soul", Kind::SculkSoul),
        ("small_gust", Kind::SmallGust),
        ("firefly", Kind::Firefly),
    ] {
        let seen = sent(&mut g, &format!("particle {name} 8.5 151 8.5 0 0 0 0 2"));
        assert_eq!(seen.iter().map(|p| p.style).collect::<Vec<_>>(), [kind; 2], "{name}");
    }
}

/// Potent sulfur's types, the leaves and a sulfur cube's goo by name, with
/// the options 26.4.1's codecs read (`GeyserParticleOptions`,
/// `GeyserBaseParticleOptions`, `ColorParticleOption`,
/// `WaterCurrentDownParticleOptions`, `BubbleColumnUpParticleOptions`).
#[test]
fn the_particle_command_makes_geysers_and_leaves() {
    let mut g = Game::new();
    g.asked();
    let mut sent = |line: &str| -> Vec<Request> {
        g.ok(&format!("particle {line} 8.5 151 8.5 0 0 0 0 1"));
        g.asked()
    };
    for (line, event, data) in [
        ("geyser{water_blocks:3}", Event::Geyser, 3),
        ("noxious_gas_cloud", Event::GasCloud, 0),
        ("sulfur_cube_goo", Event::Goo, 0),
        ("cherry_leaves", Event::Leaf, 0),
        ("yellow_poplar_leaves", Event::Leaf, 4 << 24),
        ("tinted_leaves{color:-16711936}", Event::Leaf, 5 << 24 | 0xff00),
    ] {
        match sent(line)[..] {
            [Request::Event { pos, event: e, data: d }] => {
                assert_eq!((pos, e, d), (DVec3::new(8.5, 151.0, 8.5), event, data), "{line}");
            }
            ref other => panic!("{line}: {other:?}"),
        }
    }
    for (line, kind, detail) in [
        ("noxious_gas", Kind::NoxiousGas, None),
        ("sulfur_bubbles", Kind::SulfurBubble, None),
        ("geyser_plume{water_blocks:2}", Kind::GeyserPlume, Some(Detail::Geyser { water: 2, burst: 0.0 })),
        (
            "geyser_poof{water_blocks:2,burst_impulse_base:2.0}",
            Kind::GeyserBase,
            Some(Detail::Geyser { water: 2, burst: 2.0 }),
        ),
        ("current_down{radius:0.5}", Kind::CurrentDown, Some(Detail::Radius(0.5))),
        ("bubble_column_up", Kind::BubbleColumnUp, Some(Detail::Pop(0.0))),
        ("bubble_column_up{pop_chance:1.0}", Kind::BubbleColumnUp, Some(Detail::Pop(1.0))),
    ] {
        match sent(line)[..] {
            [Request::Burst(b)] => assert_eq!((b.kind, b.detail), (kind, detail), "{line}"),
            ref other => panic!("{line}: {other:?}"),
        }
    }
    // Each leaf falls in its own colours.
    let leaf = |data| {
        let pos = DVec3::new(8.5, 151.0, 8.5);
        made(&g, &[Request::Event { pos, event: Event::Leaf, data }], Setting::All)[0]
    };
    let (green, cherry) = (leaf(5 << 24 | 0xff00), leaf(0));
    assert_eq!((green.color, cherry.color), ([0.0, 1.0, 0.0, 1.0], [1.0; 4]));
    assert!(green.velocity.y < 0.0 && cherry.velocity.y == 0.0);
}

/// `PotentSulfurBlock.animateTick` and `PotentSulfurBlockEntity`'s client
/// tickers: a pool over potent sulfur bubbles, and every twenty ticks asks
/// for a second of gas at the surface; over lava it erupts instead.
#[test]
fn potent_sulfur_gives_off_gas_and_geysers() {
    use voxelcraft::world::gen5_blocks::{Potent, potent_state};
    for (state, below, event, data) in
        [(Potent::Wet, "stone", Event::GasCloud, 0), (Potent::Continuous, "lava", Event::Geyser, 2)]
    {
        let mut g = Game::new();
        g.put(IVec3::ZERO, "potent_sulfur");
        // Two of water over it, in stone.
        for x in -3..=3i32 {
            for z in -3..=3i32 {
                for y in 1..=2 {
                    let wall = x.abs() == 3 || z.abs() == 3;
                    g.put(IVec3::new(x, y, z), if wall { "stone" } else { "water" });
                }
                if (x, z) != (0, 0) {
                    g.put(IVec3::new(x, 0, z), "stone");
                }
            }
        }
        g.put(-IVec3::Y, below);
        for tick in 1..=5 {
            g.world.tick_potent_sulfur(tick);
        }
        assert_eq!(g.world.get_block(P).and_then(potent_state), Some(state));
        g.asked();
        let mut seen = Vec::new();
        for tick in 6..=65 {
            g.world.tick_potent_sulfur(tick);
            seen.extend(g.asked());
        }
        let at =
            P.as_dvec3() + if event == Event::Geyser { DVec3::new(0.5, 3.0, 0.5) } else { DVec3::new(0.5, 3.5, 0.5) };
        assert_eq!(seen.len(), 3, "{state:?}: one a second: {seen:?}");
        for r in &seen {
            match *r {
                Request::Event { pos, event: e, data: d } => assert_eq!((pos, e, d), (at, event, data)),
                ref other => panic!("{other:?}"),
            }
        }
    }
}

/// `LiquidBlock.shouldSpreadLiquid`: lava that water reaches turns to stone
/// with level event 1501, eight large puffs over it; and so it does to what
/// it burns away.
#[test]
fn lava_and_water_hiss_as_they_meet() {
    let mut g = Game::new();
    for x in -1..=2 {
        for (y, z) in [(-1, 0), (0, -1), (0, 1)] {
            g.put(IVec3::new(x, y, z), "stone");
        }
    }
    g.put(IVec3::NEG_X, "stone");
    g.put(IVec3::X * 2, "stone");
    g.put(IVec3::ZERO, "lava");
    g.asked();
    g.put(IVec3::X, "water");
    for _ in 0..40 {
        g.world.tick_fluids(0.05);
    }
    assert_eq!(g.world.get_block(P), Some(Block::OBSIDIAN));
    let asked = g.asked();
    let hiss: Vec<Request> =
        asked.into_iter().filter(|r| matches!(r, Request::Event { event: Event::Extinguish, .. })).collect();
    assert_eq!(hiss.len(), 1);
    let smoke = made(&g, &hiss, Setting::All);
    assert_eq!(smoke.len(), 8);
    assert!(smoke.iter().all(|p| p.style == Kind::LargeSmoke && (p.pos.y - 151.2).abs() < 1e-6));
}

/// Where water evaporates: a bucket of it goes up in eight puffs in the
/// cell it was poured at (`BucketItem.emptyContents`), and a wet sponge
/// dries with eight clouds over it (level event 2009).
#[test]
fn water_steams_away_in_the_nether() {
    let mut g = Game::nether();
    g.put(IVec3::ZERO, "stone");
    g.use_on(P.as_dvec3() + DVec3::new(0.5, 0.5, 0.0), Some(Stack::new(Item::WATER_BUCKET, 1)));
    assert_eq!(g.player.inventory.slots[0].map(|s| s.item), Some(Item::BUCKET), "poured");
    let asked = g.asked();
    let puffs = of(&made(&g, &asked, Setting::All), Kind::LargeSmoke);
    assert_eq!(puffs.len(), 8);
    let cell = (P - IVec3::Z).as_dvec3();
    assert!(puffs.iter().all(|p| (p.pos - cell).min_element() >= 0.0 && (p.pos - cell).max_element() <= 1.0));
    g.put(IVec3::Y, "wet_sponge");
    assert_eq!(g.world.get_block(P + IVec3::Y).map(|b| b == voxelcraft::world::overworld_blocks::SPONGE), Some(true));
    assert_eq!(g.events(), [(Event::SpongeDries, 0)]);
    let clouds = made(&g, &[Request::event(P + IVec3::Y, Event::SpongeDries, 0)], Setting::All);
    assert_eq!(of(&clouds, Kind::Cloud).len(), 8);
}

/// `EnderEyeItem.useOn` of a frame: level event 1503, sixteen wisps out of
/// the socket.
#[test]
fn an_eye_smokes_as_it_fills_its_frame() {
    let mut g = Game::new();
    g.put(IVec3::ZERO, "end_portal_frame");
    g.use_on(P.as_dvec3() + DVec3::new(0.5, 0.5, 0.0), Some(Stack::new(Item::EYE_OF_ENDER, 1)));
    assert_eq!(g.events(), [(Event::FrameFill, 0)]);
    let smoke = made(&g, &[Request::event(P, Event::FrameFill, 0)], Setting::All);
    assert_eq!(smoke.len(), 16);
    let within = |v: f64| (5.0 / 16.0..=11.0 / 16.0).contains(&v);
    let corner = P.as_dvec3();
    assert!(smoke.iter().all(|p| p.style == Kind::Smoke
        && within(p.origin.x - corner.x)
        && within(p.origin.z - corner.z)
        && (p.origin.y - corner.y - 0.8125).abs() < 1e-6));
}

/// `ArmorStand.showBreakingParticles`: ten crumbs of oak planks from two
/// thirds up it, at the second blow and not the first.
#[test]
fn a_broken_armor_stand_crumbles_to_oak() {
    let mut g = Game::new();
    g.put(IVec3::NEG_Y, "stone");
    g.use_on(P.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), Some(Stack::new(Item::ARMOR_STAND, 1)));
    assert_eq!(g.entities.decor.len(), 1, "placed");
    g.asked();
    let eye = FEET + DVec3::Y;
    assert!(g.entities.hurt_decor(eye, DVec3::Z, 5.0, false).is_some(), "it wobbles");
    assert!(g.asked().is_empty());
    assert!(g.entities.hurt_decor(eye, DVec3::Z, 5.0, false).is_some(), "it breaks");
    let asked = g.asked();
    let [Request::Blocks { pos, block: Block::PLANKS, count: 10, .. }] = asked[..] else { panic!("{asked:?}") };
    assert!((pos - DVec3::new(8.5, 150.0 + 1.975 * 2.0 / 3.0, 8.5)).length() < 1e-6);
}

/// The pool stays at its size whatever is asked of it, and the same request
/// a guest is sent makes the same number.
#[test]
fn a_flood_of_requests_stays_inside_the_pool() {
    let mut g = Game::new();
    g.put(IVec3::NEG_Y, "stone");
    let flood = Request::event(P - IVec3::Y, Event::Smash, u32::MAX);
    let once = made(&g, &[flood], Setting::All).len();
    // `spawnSmashAttackParticles` of 750: 250 and 500.
    assert_eq!(once, 750);
    let guest = Request::from_json(&flood.to_json().unwrap()).unwrap();
    assert_eq!(made(&g, &[guest], Setting::All).len(), once);
    let mut system = System::new(1);
    for _ in 0..100 {
        system.request(flood, Setting::All, &g.world);
    }
    assert_eq!(system.pool.iter().count(), voxelcraft::particles::CAPACITY);
    let dust = Request::Burst(voxelcraft::particles::Burst::new(Kind::Dust, FEET, 1).with(Detail::Dust {
        color: [1.0; 3],
        to: None,
        scale: 4.0,
    }));
    let back = Request::from_json(&dust.to_json().unwrap()).unwrap();
    assert!(matches!(back, Request::Burst(b) if matches!(b.detail, Some(Detail::Dust { scale: 4.0, .. }))));
}

/// `SporeBlossomBlock.animateTick`: no mote starts in a cell whose
/// collision fills it (`isCollisionShapeFullBlock`), which glass and leaves
/// do as stone does.
#[test]
fn spores_drift_in_the_open_not_inside_glass() {
    for (full, name) in [("glass", "glass"), ("oak_leaves[persistent=true]", "leaves"), ("ice", "ice")] {
        let mut g = Game::new();
        g.put(IVec3::ZERO, full);
        let block = g.world.get_block(P).unwrap();
        let mut g = Game::with(ChunkData::Uniform(block));
        // Leaves don't hold one up.
        g.put(IVec3::Y, "stone");
        g.put(IVec3::ZERO, "spore_blossom");
        g.put(IVec3::NEG_Y, "air");
        // The rest of the cube round it is in the empty chunks beside.
        let inside = |p: &Particle| p.origin.x >= 0.0 && p.origin.z >= 0.0;
        let motes = of(&animated(&g, IVec3::ZERO, 200, Setting::All), Kind::SporeAir);
        assert!(motes.iter().filter(|p| !inside(p)).count() > 100, "{name}: {}", motes.len());
        for p in motes.iter().filter(|p| inside(p)) {
            let cell = (p.origin.floor().as_ivec3() - P).with_y(0);
            assert_eq!(cell, IVec3::ZERO, "{name}: {}", p.origin);
        }
    }
}
