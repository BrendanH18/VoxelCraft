//! v1.0 second gap round R12d: the hostile leftovers of R12b and R12c
//! (the spider's light, mob melee effects, the skeleton's arrow at mobs).
use glam::{DVec3, IVec3};

use super::*;
use crate::entity::{BlockSource, Entities, EntityEvent, PlayerId, Target};
use crate::physics::test_util::Grid;
use crate::simulation::difficulty::Difficulty;
use crate::simulation::effects::Effect;
use crate::simulation::lighting::SpawnLight;
use crate::world::block::Block;
use crate::world::terrain::Dimension;

fn ctx(players: Vec<Target>, light: SpawnLight, daylight: f32) -> Ctx {
    Ctx { players, daylight, spawn_light: light, spawning: false, raining: false, dimension: Dimension::Overworld }
}

fn spawn(e: &mut Entities, kind: MobKind, pos: DVec3) -> usize {
    e.spawn(kind, pos);
    e.ensure_mob_ids();
    let i = e.mobs.len() - 1;
    e.mobs[i].persistent = true;
    e.mobs[i].on_ground = true;
    i
}

/// Flat ground with one sky and block light everywhere above it.
struct Lit {
    grid: Grid,
    sky: u8,
    block: u8,
}

impl BlockSource for Lit {
    fn block(&self, p: IVec3) -> Option<Block> {
        self.grid.block(p)
    }
}

impl MobWorld for Lit {
    fn loaded(&self, _: IVec3) -> bool {
        true
    }
    fn surface(&self, _: i32, _: i32) -> Option<i32> {
        Some(self.grid.floor_y - 1)
    }
    fn exposed(&self, p: IVec3) -> bool {
        p.y >= self.grid.floor_y && self.sky == 15
    }
    fn block_light(&self, _: IVec3) -> u8 {
        self.block
    }
    fn sky_light_level(&self, _: IVec3) -> Option<u8> {
        Some(self.sky)
    }
}

/// `getLightLevelDependentMagicValue` reads the light at the spider's
/// eyes: a spider in a dark cave at noon takes its target, one under
/// torchlight at night doesn't; the value is Java's curve.
#[test]
fn spiders_read_the_light_at_their_eyes() {
    let player = |at| vec![Target::new(PlayerId(1), at, true)];
    let at = DVec3::new(6.5, 0.0, 0.5);
    for (sky, block, light, daylight, hunts) in [
        // A cave at noon: no sky light reaches it.
        (0, 0, SpawnLight::DAY, 1.0, true),
        // Open sky at noon.
        (15, 0, SpawnLight::DAY, 1.0, false),
        // Torchlight at night.
        (15, 14, SpawnLight::NIGHT, 0.0, false),
        // Open sky at night.
        (15, 0, SpawnLight::NIGHT, 0.0, true),
    ] {
        let world = Lit { grid: Grid::flat(0), sky, block };
        let mut e = Entities::new(5);
        let s = spawn(&mut e, MobKind::Spider, DVec3::new(0.5, 0.0, 0.5));
        let c = ctx(player(at), light, daylight);
        for _ in 0..60 {
            e.update(0.05, &world, &c);
        }
        assert_eq!(e.mobs[s].hostile_target().is_some(), hunts, "sky {sky} block {block} daylight {daylight}");
    }
    // Java's numbers: raw 7 gives 7/15 / (4 - 3 * 7/15) = 0.1795...
    let world = Lit { grid: Grid::flat(0), sky: 7, block: 0 };
    let m = Mob::new(MobKind::Spider, DVec3::new(0.5, 0.0, 0.5), 0.0);
    let v = m.light_magic_value(&world, &ctx(Vec::new(), SpawnLight::DAY, 1.0));
    let raw = 7.0f32 / 15.0;
    assert!((v - raw / (4.0 - 3.0 * raw)).abs() < 1e-6, "{v}");
}

/// A wither skeleton's melee hit on a mob withers it for 200 ticks and a
/// cave spider's poisons it for 7 seconds on Normal and 15 on Hard (none
/// on Easy), as on players; a hit the target refuses adds nothing, and
/// `canBeAffected` keeps Poison off the undead.
#[test]
fn wither_skeletons_and_cave_spiders_hit_mobs_with_their_effects() {
    let hit = |e: &mut Entities, target: usize, attacker: usize| {
        let (target, attacker) = (e.mobs[target].uid, e.mobs[attacker].uid);
        let mut events =
            vec![EntityEvent::MobHit { target, attacker, damage: 1.0, knockback: DVec3::ZERO, melee: true }];
        e.resolve_mob_hits(&mut events);
    };
    let mut e = Entities::new(3);
    let ws = spawn(&mut e, MobKind::WitherSkeleton, DVec3::new(0.5, 0.0, 0.5));
    let pig = spawn(&mut e, MobKind::Pig, DVec3::new(1.5, 0.0, 0.5));
    hit(&mut e, pig, ws);
    assert_eq!(e.mobs[pig].effects.get(Effect::Wither).map(|a| (a.amplifier, a.ticks)), Some((0, 200)));
    for (difficulty, ticks) in
        [(Difficulty::Easy, None), (Difficulty::Normal, Some(140)), (Difficulty::Hard, Some(300))]
    {
        let mut e = Entities::new(3);
        let cs = spawn(&mut e, MobKind::CaveSpider, DVec3::new(0.5, 0.0, 0.5));
        let pig = spawn(&mut e, MobKind::Pig, DVec3::new(1.5, 0.0, 0.5));
        let zombie = spawn(&mut e, MobKind::Zombie, DVec3::new(-1.5, 0.0, 0.5));
        e.mobs[cs].difficulty = difficulty;
        hit(&mut e, pig, cs);
        assert_eq!(e.mobs[pig].effects.get(Effect::Poison).map(|a| a.ticks), ticks, "{difficulty:?}");
        hit(&mut e, zombie, cs);
        assert!(!e.mobs[zombie].effects.has(Effect::Poison), "the undead aren't poisoned");
    }
    // A projectile (not melee) adds nothing.
    let mut e = Entities::new(3);
    let ws = spawn(&mut e, MobKind::WitherSkeleton, DVec3::new(0.5, 0.0, 0.5));
    let pig = spawn(&mut e, MobKind::Pig, DVec3::new(1.5, 0.0, 0.5));
    let (target, attacker) = (e.mobs[pig].uid, e.mobs[ws].uid);
    let mut events = vec![EntityEvent::MobHit { target, attacker, damage: 1.0, knockback: DVec3::ZERO, melee: false }];
    e.resolve_mob_hits(&mut events);
    assert!(!e.mobs[pig].effects.has(Effect::Wither));
}

/// `AbstractSkeleton.performRangedAttack` at a mob: the arrow starts at
/// the skeleton's x and z, 0.1 below its eyes, and flies at 1.6 blocks a
/// tick toward the target's third of its height, lifted by a fifth of the
/// horizontal distance (within the spread); the stray's arrow carries
/// Slowness.
#[test]
fn skeleton_arrows_at_mobs_are_javas() {
    let view = View {
        pos: DVec3::new(10.0, 0.0, 0.0),
        eye: 2.43,
        shape: crate::physics::Shape { half_width: 0.7, height: 2.7 },
        alive: true,
    };
    let pos = DVec3::new(0.0, 0.0, 0.0);
    let eye_y = 1.74;
    let mut rng = Rng::new(9);
    let (from, vel) = java_mob_arrow(pos, eye_y, &view, Difficulty::Peaceful, &mut rng);
    assert_eq!(from, DVec3::new(0.0, eye_y - 0.1, 0.0));
    // Peaceful's uncertainty is 14: compare the direction loosely, the
    // speed exactly (the triangle noise is added before scaling).
    let aim = DVec3::new(10.0, 2.7 / 3.0 - (eye_y - 0.1) + 10.0 * f64::from(0.2_f32), 0.0).normalize();
    assert!((vel.normalize() - aim).length() < 0.25, "{vel}");
    let (_, exact) = {
        // With no spread at all (`uncertainty` 14 - 4 * 3 = 2 on Hard is
        // the smallest): within 0.07 of the aim.
        java_mob_arrow(pos, eye_y, &view, Difficulty::Hard, &mut rng)
    };
    assert!((exact.normalize() - aim).length() < 0.07, "{exact}");
    let speed = exact.length() / crate::knockback::TICK_RATE;
    assert!((1.5..1.7).contains(&speed), "{speed}");

    // Through the bow goal: a stray at a baby turtle on land looses a Java
    // mob arrow with Slowness.
    let world = Grid::flat(0);
    let mut e = Entities::new(11);
    let stray = spawn(&mut e, MobKind::Stray, DVec3::new(0.5, 0.0, 0.5));
    let bow = crate::inventory::Stack::new(crate::item::Item::BOW, 1);
    e.mobs[stray].equipment.set(crate::entity::equipment::Slot::MainHand, Some(bow));
    let turtle = spawn(&mut e, MobKind::Turtle, DVec3::new(10.5, 0.0, 0.5));
    e.mobs[turtle].baby = true;
    let uid = e.mobs[stray].uid;
    let c = ctx(Vec::new(), SpawnLight::NIGHT, 0.0);
    let mut effect = None;
    for _ in 0..300 {
        e.update(0.05, &world, &c);
        if let Some(a) = e.arrows.iter().find(|a| a.shooter == Some(uid)) {
            effect = Some(a.custom_effect.map(|(e, _, _)| e));
            break;
        }
    }
    let effect = effect.expect("the stray shoots the turtle");
    assert_eq!(effect, Some(Effect::Slowness));
}

// ------------------------------------------------------------ endermen

/// `Enderman.registerGoals`: the goal and target tables in Java's order,
/// priorities and flags.
#[test]
fn the_enderman_tables_are_javas() {
    let (g, gs, t, ts) = tables(MobKind::Enderman).unwrap();
    let goals: Vec<(G, u8, u8, bool)> =
        g.iter().zip(gs).map(|(&g, s)| (g, s.priority, s.flags, s.every_tick)).collect();
    assert_eq!(
        goals,
        [
            (G::Float, 0, JUMP, true),
            (G::Freeze, 1, JUMP | MOVE, false),
            (G::Melee, 2, MOVE | LOOK, true),
            (G::Stroll, 7, MOVE, false),
            (G::Look, 8, LOOK, false),
            (G::RandomLook, 8, MOVE | LOOK, true),
            (G::LeaveBlock, 10, 0, false),
            (G::TakeBlock, 11, 0, false),
        ]
    );
    let targets: Vec<(T, u8, u8)> = t.iter().zip(ts).map(|(&t, s)| (t, s.priority, s.flags)).collect();
    assert_eq!(
        targets,
        [(T::EndermanLook, 1, TARGET), (T::HurtBy, 2, TARGET), (T::Endermites, 3, TARGET), (T::ResetAnger, 4, TARGET)]
    );
    // `#enderman_holdable` resolves whole in the game's registry.
    assert_eq!(holdable_blocks().len(), enderman_holdable_names(), "every holdable block resolves");
    assert!(enderman::holdable(Block::GRASS) && enderman::holdable(Block::POPPY) && !enderman::holdable(Block::STONE));
}

fn enderman_holdable_names() -> usize {
    45
}

/// A player's stare: `EndermanLookForPlayerGoal` holds the starer
/// pending for `adjustedTickDelay(5)` updates, then targets them with the
/// stare sound; a carved pumpkin on their head hides the stare.
#[test]
fn a_stare_angers_an_enderman_unless_the_player_wears_a_carved_pumpkin() {
    let world = Grid::flat(0);
    for disguised in [false, true] {
        let mut e = Entities::new(21);
        let m = spawn(&mut e, MobKind::Enderman, DVec3::new(10.5, 0.0, 0.5));
        let player = DVec3::new(0.5, 0.0, 0.5);
        let eye = player + DVec3::Y * crate::player::EYE_HEIGHT;
        let look = (e.mobs[m].pos + DVec3::Y * e.mobs[m].eye_height() - eye).normalize();
        let t = Target { look, gaze_disguise: disguised, ..Target::new(PlayerId(1), player, true) };
        let c = ctx(vec![t], SpawnLight::NIGHT, 0.0);
        let (mut screamed, mut targeted_at) = (false, None);
        for tick in 0..40 {
            let events = e.update(0.05, &world, &c);
            screamed |= events.iter().any(|ev| matches!(ev, EntityEvent::Sound { sound: MobSound::Scream, .. }));
            if targeted_at.is_none() && e.mobs[m].hostile_target().is_some() {
                targeted_at = Some(tick);
            }
        }
        if disguised {
            assert_eq!(targeted_at, None, "a carved pumpkin hides the stare");
            assert!(!screamed);
        } else {
            // `canUse` on a full update, then three more updates (the
            // first two ticks are both full ones).
            let at = targeted_at.expect("the stare angers it");
            assert!((2..=10).contains(&at), "{at}");
            assert!(screamed);
            assert_eq!(e.mobs[m].anger_target(), Some(PlayerId(1)), "the persistent anger target");
            assert!(e.mobs[m].provoked >= 20.0 && e.mobs[m].provoked <= 39.0);
        }
    }
}

/// `LivingEntity.randomTeleport` for `Enderman.teleport(x, y, z)`: down to
/// the first solid block, not onto `#enderman_does_not_teleport_to`, not
/// where the block under its feet holds water, not into a block.
#[test]
fn enderman_teleports_are_javas_random_teleport() {
    let mut world = Grid::flat(0);
    world.set(IVec3::new(5, -1, 5), Block::WATER);
    world.set(IVec3::new(7, -1, 7), crate::world::block::Block::MAGMA);
    world.set(IVec3::new(9, 0, 9), Block::STONE);
    world.set(IVec3::new(9, 1, 9), Block::STONE);
    world.set(IVec3::new(9, 2, 9), Block::STONE);
    let mut m = Mob::new(MobKind::Enderman, DVec3::new(0.5, 0.0, 0.5), 0.0);
    let mut events = Vec::new();
    assert!(m.enderman_teleport_to(&world, DVec3::new(3.5, 12.0, 3.5), &mut events));
    assert_eq!(m.pos, DVec3::new(3.5, 0.0, 3.5), "dropped onto the ground");
    assert!(events.iter().any(|ev| matches!(ev, EntityEvent::Sound { sound: MobSound::Teleport, .. })));
    assert!(!m.enderman_teleport_to(&world, DVec3::new(5.5, 3.0, 5.5), &mut events), "over water");
    assert!(!m.enderman_teleport_to(&world, DVec3::new(7.5, 3.0, 7.5), &mut events), "onto magma");
    // Over a pillar it stands on top; inside it, never.
    assert!(m.enderman_teleport_to(&world, DVec3::new(9.5, 5.0, 9.5), &mut events));
    assert_eq!(m.pos.y, 3.0);
    assert!(!m.enderman_teleport_to(&world, DVec3::new(9.5, 1.5, 9.5), &mut events), "inside the pillar");
    // Not while riding.
    m.riding = Some(7);
    assert!(!m.enderman_teleport_to(&world, DVec3::new(3.5, 3.0, 3.5), &mut events));
}

/// `EndermanTakeBlockGoal.tick` takes a holdable block its clip reaches
/// first (the default state, `removeBlock` with `block_destroy`), and
/// `EndermanLeaveBlockGoal.tick` puts it down in air over a full block,
/// never into an occupied cell.
#[test]
fn endermen_take_and_leave_blocks() {
    let mut world = Grid::flat(0);
    // Grass blocks at its feet all round (a full outline the clip meets;
    // a flower's is offset in its cell, so the clip from the enderman's
    // block may pass it by, as in Java).
    for x in -2..=2 {
        for z in -2..=2 {
            if (x, z) != (0, 0) {
                world.set(IVec3::new(x, 0, z), Block::GRASS);
            }
        }
    }
    let mut m = Mob::new(MobKind::Enderman, DVec3::new(0.5, 0.0, 0.5), 0.0);
    let mut rng = Rng::new(3);
    let mut events = Vec::new();
    for _ in 0..500 {
        m.take_block_tick(&world, &mut rng, &mut events);
        if m.carried_block.is_some() {
            break;
        }
    }
    assert_eq!(m.carried_block, Some(Block::GRASS));
    let taken = events.iter().find_map(|ev| match ev {
        EntityEvent::AnimalBlock { cell, from, to: Block::AIR, by } if *from == Block::GRASS => Some((*cell, *by)),
        _ => None,
    });
    let (cell, by) = taken.expect("removeBlock");
    assert_eq!(by, Some(m.uid));
    // Within one cell (the clip from its block reaches a poppy farther off
    // only past the nearer ones' outlines when they don't cross it).
    assert!((cell - IVec3::new(0, 0, 0)).abs().max_element() <= 2 && cell.y == 0, "{cell}");

    // Leave a poppy: flat stone, nothing in the way.
    m.carried_block = Some(Block::POPPY);
    let world = Grid::flat(0);
    let mut events = Vec::new();
    for _ in 0..200 {
        m.leave_block_tick(&world, &mut rng, &|_| false, &mut events);
        if m.carried_block.is_none() {
            break;
        }
    }
    // A poppy can't stay on stone (`canSurvive`): it never went down.
    assert_eq!(m.carried_block, Some(Block::POPPY));
    assert!(events.is_empty(), "{events:?}");
    // On grass it does, but never into an occupied cell.
    let mut grass = Grid::flat(0);
    for x in -2..=2 {
        for z in -2..=2 {
            grass.set(IVec3::new(x, -1, z), Block::GRASS);
        }
    }
    m.carried_block = Some(Block::POPPY);
    let mut events = Vec::new();
    for _ in 0..200 {
        m.leave_block_tick(&grass, &mut rng, &|_| true, &mut events);
    }
    assert!(m.carried_block.is_some() && events.is_empty(), "every cell occupied");
    for _ in 0..200 {
        m.leave_block_tick(&grass, &mut rng, &|_| false, &mut events);
        if m.carried_block.is_none() {
            break;
        }
    }
    let placed = events.iter().find_map(|ev| match ev {
        EntityEvent::AnimalBlock { cell, from: Block::AIR, to, .. } if *to == Block::POPPY => Some(*cell),
        _ => None,
    });
    let cell = placed.expect("placed on grass");
    assert_eq!(cell.y, 0, "at its feet, over the grass");

    // v1.14 Track 2: a cactus wants its four sides open too.
    let (mut sand, mut rows) = (Grid::flat(0), Grid::flat(0));
    for x in -4..=4 {
        for z in -4..=4 {
            sand.set(IVec3::new(x, -1, z), Block::SAND);
            rows.set(IVec3::new(x, -1, z), Block::SAND);
            if x % 2 != 0 {
                rows.set(IVec3::new(x, 0, z), Block::STONE);
            }
        }
    }
    m.carried_block = Some(Block::CACTUS);
    for _ in 0..200 {
        m.leave_block_tick(&rows, &mut rng, &|_| false, &mut Vec::new());
    }
    assert_eq!(m.carried_block, Some(Block::CACTUS), "stone beside every cell");
    for _ in 0..200 {
        m.leave_block_tick(&sand, &mut rng, &|_| false, &mut Vec::new());
    }
    assert_eq!(m.carried_block, None);
}

/// Save and reload: the carried block (`carriedBlockState`) and the
/// anger survive; the enderman stays persistent while it carries; killed,
/// it drops the block (`dropCustomDeathLoot` with a Silk Touch axe).
#[test]
fn an_enderman_keeps_its_block_through_a_save_and_drops_it_on_death() {
    let mut e = Entities::new(5);
    let m = spawn(&mut e, MobKind::Enderman, DVec3::new(0.5, 0.0, 0.5));
    e.mobs[m].carried_block = Some(Block::GRASS);
    e.mobs[m].angry_player = Some(PlayerId(1));
    e.mobs[m].provoked = 25.0;
    let text = e.nether_mobs_to_string();
    let mut loaded = Entities::new(1);
    loaded.load_nether_mobs(&text);
    let r = &loaded.mobs[0];
    assert_eq!((r.kind, r.carried_block), (MobKind::Enderman, Some(Block::GRASS)));
    assert_eq!(r.anger_target(), Some(PlayerId(1)));
    // `readPersistentAngerSaveData` makes the anger target its target.
    assert_eq!(r.hostile_target(), Some(Foe::Player(PlayerId(1))));
    // A record from before R12d (no `carried_block`) loads empty-handed,
    // and a stray id that isn't a holdable block is dropped.
    assert!(text.contains(&format!("\"carried_block\":{}", Block::GRASS.0)), "{text}");
    let old = text.replace(&format!("\"carried_block\":{}", Block::GRASS.0), "\"carried_block\":1");
    let mut loaded = Entities::new(1);
    loaded.load_nether_mobs(&old);
    assert_eq!(loaded.mobs[0].carried_block, None);

    // Killed: the grass block drops.
    let pos = e.mobs[m].pos;
    e.mobs[m].dying = Some(0.0);
    e.mobs[m].health = 0.0;
    e.drop_loot_killed(MobKind::Enderman, pos, 0, false);
    assert!(e.items.iter().any(|it| it.stack.item == crate::item::Item::from_block(Block::GRASS)), "the block drops");
    assert_eq!(e.mobs[m].carried_block, None);
}

/// `customServerAiStep`: by day, under the open sky and 600 ticks after
/// its target last changed, an enderman teleports away.
#[test]
fn endermen_teleport_out_of_daylight_after_600_ticks() {
    let world = Grid::flat(0);
    let mut e = Entities::new(13);
    spawn(&mut e, MobKind::Enderman, DVec3::new(0.5, 0.0, 0.5));
    let c = ctx(Vec::new(), SpawnLight::DAY, 1.0);
    let mut first = None;
    for tick in 0..900 {
        let events = e.update(0.05, &world, &c);
        if first.is_none() && events.iter().any(|ev| matches!(ev, EntityEvent::Sound { sound: MobSound::Teleport, .. }))
        {
            first = Some(tick);
        }
    }
    let at = first.expect("it teleports in daylight");
    assert!(at >= 600, "not before 600 ticks: {at}");
}

// ------------------------------------------------------------ cubes

/// `AbstractCubeMob.registerGoals` with the slime's and magma cube's
/// behaviour and target goals.
#[test]
fn the_cube_tables_are_javas() {
    for kind in [MobKind::Slime, MobKind::MagmaCube] {
        let (g, gs, t, ts) = tables(kind).unwrap();
        let goals: Vec<(G, u8, u8, bool)> =
            g.iter().zip(gs).map(|(&g, s)| (g, s.priority, s.flags, s.every_tick)).collect();
        assert_eq!(
            goals,
            [
                (G::CubeFloat, 1, JUMP | MOVE, true),
                (G::CubeDirection, 4, LOOK, false),
                (G::CubeJumping, 5, JUMP | MOVE, false),
                (G::CubeAttack, 2, LOOK, true),
            ]
        );
        let targets: Vec<(T, u8)> = t.iter().zip(ts).map(|(&t, s)| (t, s.priority)).collect();
        assert_eq!(targets, [(T::Players, 1), (T::Golems, 3)]);
    }
}

/// `CubeMobMoveControl`: a calm slime jumps after `getJumpDelay` (10 to 29)
/// counted on the full updates only (the jumping goal asks every other
/// tick), so at least 20 ticks apart; a magma cube waits four times as
/// long. Each jump is the jump power (a magma cube's plus a tenth of its
/// size).
#[test]
fn cubes_jump_on_javas_delays() {
    let world = Grid::flat(0);
    for (kind, min_gap) in [(MobKind::Slime, 20), (MobKind::MagmaCube, 80)] {
        let mut e = Entities::new(8);
        let m = spawn(&mut e, kind, DVec3::new(0.5, 0.0, 0.5));
        e.mobs[m].size = 2;
        let c = ctx(Vec::new(), SpawnLight::NIGHT, 0.0);
        let (mut takeoffs, mut was_ground, mut peak_vy) = (Vec::new(), true, 0.0f64);
        for tick in 0..800 {
            e.update(0.05, &world, &c);
            let mob = &e.mobs[m];
            if was_ground && !mob.on_ground {
                takeoffs.push(tick);
                peak_vy = peak_vy.max(mob.vel.y / crate::knockback::TICK_RATE);
            }
            was_ground = mob.on_ground;
        }
        assert!(takeoffs.len() >= 2, "{kind:?} jumps: {takeoffs:?}");
        assert!(takeoffs.windows(2).all(|w| w[1] - w[0] >= min_gap), "{kind:?}: {takeoffs:?}");
        // The first tick's motion after the jump and gravity: below the
        // jump power, above it less one tick's fall.
        let power = 0.42 + if kind == MobKind::MagmaCube { 0.2 } else { 0.0 };
        assert!(peak_vy <= power + 1e-3 && peak_vy > power - 0.2, "{kind:?} {peak_vy}");
    }
}

/// `dealDamage` by contact: a big slime touching a player hits for its
/// size (the player's hurt cooldown decides how often); a tiny slime never
/// hurts; a tiny magma cube hits for 3. A player 5 blocks up isn't a
/// target (the predicate allows 4); one 3 up is.
#[test]
fn cubes_hurt_by_contact_and_target_within_four_blocks_up_or_down() {
    let world = Grid::flat(0);
    for (kind, size, damage) in
        [(MobKind::Slime, 4u8, Some(4.0)), (MobKind::Slime, 1, None), (MobKind::MagmaCube, 1, Some(3.0))]
    {
        let mut e = Entities::new(9);
        let m = spawn(&mut e, kind, DVec3::new(0.5, 0.0, 0.5));
        e.mobs[m].size = size;
        // Half a block between their boxes (the slime is 0.52 wide a size).
        let player = Target::new(PlayerId(1), DVec3::new(0.5 + f64::from(size) * 0.26 + 0.3 + 0.5, 0.0, 0.5), true);
        let c = ctx(vec![player], SpawnLight::NIGHT, 0.0);
        let mut hit = None;
        for _ in 0..10 {
            for ev in e.update(0.05, &world, &c) {
                if let EntityEvent::PlayerHit { damage, .. } = ev {
                    hit = Some(damage);
                }
            }
        }
        assert_eq!(hit, damage, "{kind:?} size {size}");
    }
    for (up, targets) in [(5.0, false), (3.0, true)] {
        let mut e = Entities::new(10);
        let m = spawn(&mut e, MobKind::Slime, DVec3::new(0.5, 0.0, 0.5));
        let mut world = Grid::flat(0);
        world.set(IVec3::new(8, i32::try_from(up as i64).unwrap() - 1, 0), Block::STONE);
        let c = ctx(vec![Target::new(PlayerId(1), DVec3::new(8.5, up, 0.5), true)], SpawnLight::NIGHT, 0.0);
        for _ in 0..60 {
            e.update(0.05, &world, &c);
        }
        assert_eq!(e.mobs[m].hostile_target().is_some(), targets, "{up} up");
    }
}

// ------------------------------------------------------------ endermites, blazes, ghasts

/// `Endermite`, `Blaze` and `Ghast.registerGoals` in Java's order,
/// priorities and flags.
#[test]
fn the_endermite_blaze_and_ghast_tables_are_javas() {
    let rows = |kind| {
        let (g, gs, t, ts) = tables(kind).unwrap();
        let goals: Vec<(G, u8, u8, bool)> =
            g.iter().zip(gs).map(|(&g, s)| (g, s.priority, s.flags, s.every_tick)).collect();
        let targets: Vec<(T, u8)> = t.iter().zip(ts).map(|(&t, s)| (t, s.priority)).collect();
        (goals, targets)
    };
    let (g, t) = rows(MobKind::Endermite);
    assert_eq!(
        g,
        [
            (G::Float, 1, JUMP, true),
            (G::Climb, 1, JUMP, true),
            (G::Melee, 2, MOVE | LOOK, true),
            (G::Stroll, 3, MOVE, false),
            (G::Look, 7, LOOK, false),
            (G::RandomLook, 8, MOVE | LOOK, true),
        ]
    );
    assert_eq!(t, [(T::HurtBy, 1), (T::Players, 2)]);
    assert!(alerts_others(MobKind::Endermite) && alerts_others(MobKind::Blaze));
    let (g, t) = rows(MobKind::Blaze);
    assert_eq!(
        g,
        [
            (G::BlazeAttack, 4, MOVE | LOOK, true),
            (G::TowardsHome, 5, MOVE, false),
            (G::Stroll, 7, MOVE, false),
            (G::Look, 8, LOOK, false),
            (G::RandomLook, 8, MOVE | LOOK, true),
        ]
    );
    assert_eq!(t, [(T::HurtBy, 1), (T::Players, 2)]);
    let (g, t) = rows(MobKind::Ghast);
    assert_eq!(g, [(G::GhastFloat, 5, MOVE, false), (G::GhastLook, 7, LOOK, true), (G::GhastShoot, 7, 0, true)]);
    assert_eq!(t, [(T::Players, 1)]);
}

/// `BlazeAttackGoal` in ticks: in sight within its follow range a blaze
/// charges 60 ticks, then fires three small fireballs 6 ticks apart, rests
/// 100 and charges 60 again: shots 6, 6 and 166 ticks apart.
#[test]
fn blazes_fire_their_bursts_on_javas_ticks() {
    let world = Grid::flat(0);
    let mut e = Entities::new(12);
    let b = spawn(&mut e, MobKind::Blaze, DVec3::new(0.5, 0.0, 0.5));
    let c = ctx(vec![Target::new(PlayerId(1), DVec3::new(10.5, 0.0, 0.5), true)], SpawnLight::NIGHT, 0.0);
    let mut shots = Vec::new();
    let mut started = None;
    for tick in 0..600 {
        let events = e.update(0.05, &world, &c);
        if started.is_none() && e.mobs[b].hostile_target().is_some() {
            started = Some(tick);
        }
        // The shot's sound (level event 1018); the fireball itself goes
        // into the entities' list.
        if events.iter().any(|ev| matches!(ev, EntityEvent::Sound { sound: MobSound::Fireball, .. })) {
            shots.push(tick);
        }
    }
    assert!(shots.len() >= 6, "{shots:?}");
    let gaps: Vec<i32> = shots.windows(2).map(|w| w[1] - w[0]).take(4).collect();
    assert_eq!(gaps, [6, 6, 166, 6], "{shots:?} (target at {started:?})");
}

// ------------------------------------------------------------ witches

/// `RangedAttackGoal(1.0, 60, 10)` and `Witch.performRangedAttack`: a
/// witch throws every 60 ticks while it sees its target, Poison at a
/// healthy player within 8 blocks and Slowness at one farther off, from
/// its eyes less 0.1 at 0.75 blocks a tick.
#[test]
fn witches_throw_on_javas_ranged_attack_timing() {
    let world = Grid::flat(0);
    for (x, expected) in [(6.5, "poison"), (9.5, "slowness")] {
        let mut e = Entities::new(17);
        let w = spawn(&mut e, MobKind::Witch, DVec3::new(0.5, 0.0, 0.5));
        let c = ctx(vec![Target::new(PlayerId(1), DVec3::new(x, 0.0, 0.5), true)], SpawnLight::NIGHT, 0.0);
        let mut throws = Vec::new();
        let mut seen = 0;
        for tick in 0..400 {
            e.update(0.05, &world, &c);
            // Each new splash potion, as it leaves the witch's hand.
            if e.potions.len() > seen {
                let p = &e.potions[e.potions.len() - 1];
                throws.push((tick, p.previous_pos, p.vel, p.potion));
            }
            seen = e.potions.len();
        }
        assert!(throws.len() >= 3, "{x}: {} throws", throws.len());
        let gaps: Vec<i32> = throws.windows(2).map(|p| p[1].0 - p[0].0).collect();
        assert!(gaps.iter().all(|g| *g == 60), "{x}: {gaps:?}");
        let (_, from, vel, potion) = throws[0];
        assert_eq!(Some(potion), crate::potion::Potion::from_id(expected), "{x}");
        let eye = e.mobs[w].look_eye().y;
        assert!((from.y - (eye - 0.1)).abs() < 0.5, "{from}");
        let speed = vel.length() / crate::knockback::TICK_RATE;
        assert!((0.5..0.9).contains(&speed), "{speed}");
    }
}

/// `Level.clip` with outlines: from the middle of a cell to the next, the
/// next cell's grass block is the first outline met; past it, the far one
/// isn't reached.
#[test]
fn the_outline_clip_meets_the_first_block() {
    let mut w = Grid::flat(0);
    w.set(IVec3::new(1, 0, 0), Block::GRASS);
    w.set(IVec3::new(2, 0, 0), Block::GRASS);
    let from = DVec3::new(0.5, 0.5, 0.5);
    let d = DVec3::new(1.0, 0.0, 0.0);
    let hit = crate::physics::ray_shape(&w, IVec3::new(1, 0, 0), from, d);
    assert!(hit.is_some_and(|(t, _)| (t - 0.5).abs() < 1e-9), "{hit:?}");
    assert_eq!(enderman::first_outline_hit(&w, from, DVec3::new(1.5, 0.5, 0.5)), Some(IVec3::new(1, 0, 0)));
    assert_eq!(enderman::first_outline_hit(&w, from, DVec3::new(2.5, 0.5, 0.5)), Some(IVec3::new(1, 0, 0)));
    assert!(enderman::holdable(w.block(IVec3::new(1, 0, 0)).unwrap()));
}
