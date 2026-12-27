//! v1.2 Track 8: the world rules of the block states it added: vines on
//! several faces ([`super::vines`]), kelp and cave vine ages
//! ([`super::plant_ages`]), snowy podzol and mycelium
//! ([`super::snowy`]) and beds with their facing
//! ([`super::bed_facing`]), with generation 9's use of them.

use std::sync::Arc;

use glam::IVec3;

use super::World;
use super::block::{Block, Facing};
use super::chunk::ChunkData;
use super::overworld_blocks as ob;
use super::plant_ages::{Head, MAX_AGE};
use super::terrain::{Dimension, Generation, Generator};
use super::vines::{self, ALL, UP, bit, faces, vine};

fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(5)), Default::default(), 2);
    for y in w.generator.dimension.chunk_rows() {
        for x in -1..=1 {
            for z in -1..=1 {
                w.insert_chunk(IVec3::new(x, y, z), Arc::new(ChunkData::Uniform(Block::AIR)), false);
            }
        }
    }
    w
}

const V: IVec3 = IVec3::new(5, 100, 5);

/// `VineBlock.getStateForPlacement`: a vine placed into a vine adds the
/// first free face the player looks toward that has support; with every
/// face taken the cell takes no placement.
#[test]
fn placing_a_vine_on_a_vine_adds_a_face() {
    let mut w = world();
    w.set_block(V + IVec3::NEG_Z, Block::STONE);
    w.set_block(V + IVec3::X, Block::STONE);
    // Clicking the north stone's south face, looking north.
    let dirs = vines::looking_directions(glam::Vec3::new(0.0, -0.3, -1.0).normalize(), IVec3::Z, false);
    let first = vines::placed(ob::VINE, V, dirs, |c| w.get_block(c)).unwrap().unwrap();
    assert_eq!(faces(first), Some(bit(Facing::North)));
    w.set_block(V, first);
    // Clicking the vine itself (it is replaceable), looking east.
    assert!(w.get_block(V).unwrap().is_replaceable());
    let dirs = vines::looking_directions(glam::Vec3::new(1.0, -0.2, 0.1).normalize(), IVec3::NEG_X, true);
    let second = vines::placed(ob::VINE, V, dirs, |c| w.get_block(c)).unwrap().unwrap();
    assert_eq!(faces(second), Some(bit(Facing::North) | bit(Facing::East)));
    w.set_block(V, second);
    // No supported face is left (south, west and up are open air).
    let dirs = vines::looking_directions(glam::Vec3::new(0.0, 1.0, 0.0), IVec3::NEG_Y, true);
    assert_eq!(vines::placed(ob::VINE, V, dirs, |c| w.get_block(c)), Some(None));
    // A full vine is never replaced.
    assert!(!vine(ALL).unwrap().is_replaceable());
    // Every vine state is the vine for its item and drops.
    assert_eq!(second.base(), ob::VINE);
    assert_eq!(super::overworld_blocks::sheared_drop(second), Some(ob::VINE.into()));
    assert!(second.is_climbable());
}

/// `VineBlock.updateShape`: faces go one at a time with their support; a
/// hanging vine keeps a face while the vine above has it, and goes when
/// that vine does; a vine left with no face is destroyed and, without
/// shears, drops nothing.
#[test]
fn vines_lose_faces_with_their_support() {
    let mut w = world();
    w.set_block(V + IVec3::NEG_Z, Block::STONE);
    w.set_block(V + IVec3::X, Block::STONE);
    w.set_block(V, vine(bit(Facing::North) | bit(Facing::East)).unwrap());
    // Hanging below: its north face holds to the vine above.
    let below = V - IVec3::Y;
    w.set_block(below, vine(bit(Facing::North)).unwrap());
    assert_eq!(w.get_block(below).and_then(faces), Some(bit(Facing::North)));
    // The east wall goes: the east face goes.
    w.set_block(V + IVec3::X, Block::AIR);
    assert_eq!(w.get_block(V).and_then(faces), Some(bit(Facing::North)));
    assert_eq!(w.get_block(below).and_then(faces), Some(bit(Facing::North)));
    // The north wall goes: the vine and the one hanging from it go too.
    w.drops.clear();
    w.set_block(V + IVec3::NEG_Z, Block::AIR);
    assert_eq!(w.get_block(V), Some(Block::AIR));
    assert_eq!(w.get_block(below), Some(Block::AIR));
    assert!(w.drops.is_empty(), "vines drop only to shears");
    // A change below a vine leaves it (`updateShape` from below is the
    // block's default).
    w.set_block(V + IVec3::Y, Block::STONE);
    w.set_block(V, vine(UP).unwrap());
    w.set_block(V - IVec3::Y, Block::STONE);
    w.set_block(V - IVec3::Y, Block::AIR);
    assert_eq!(w.get_block(V), Some(ob::CEILING_VINE));
}

/// `VineBlock.randomTick` under `spread_vines`: off, nothing changes; on,
/// a vine on a big wall spreads, and every vine it makes holds its faces.
#[test]
fn vines_spread_only_with_the_rule() {
    for spread in [false, true] {
        let mut w = world();
        w.rules.spread_vines = spread;
        for y in 95..=106 {
            for x in 0..=10 {
                w.set_block(IVec3::new(x, y, 4), Block::STONE);
            }
        }
        w.set_block(V, vine(bit(Facing::North)).unwrap());
        for _ in 0..600 {
            w.tick_vine(V, w.get_block(V).unwrap());
        }
        let mut found = Vec::new();
        for y in 90..=110 {
            for z in 0..=10 {
                for x in -2..=12 {
                    let p = IVec3::new(x, y, z);
                    if let Some(m) = w.get_block(p).and_then(faces) {
                        found.push((p, m));
                    }
                }
            }
        }
        if !spread {
            assert_eq!(found, [(V, bit(Facing::North))]);
            continue;
        }
        assert!(found.len() > 1, "spread: {found:?}");
        for (p, m) in found {
            assert_eq!(vines::updated(m, &|o| w.get_block(p + o)), m, "{p}: {m:05b} unsupported");
        }
    }
}

/// `GrowingPlantHeadBlock`: a kelp head grows a head one age older into
/// the water above, and at 25 stops: it no longer random-ticks. Bone meal
/// grows one block at the next age; a body exposed by breaking the head
/// becomes a head below 25.
#[test]
fn kelp_grows_by_age_and_stops_at_25() {
    let mut w = world();
    let floor = IVec3::new(3, 60, 3);
    w.set_block(floor, Block::SAND);
    for y in 1..=6 {
        w.set_block(floor + IVec3::Y * y, Block::WATER);
    }
    let at = floor + IVec3::Y;
    w.set_block(at, Head::Kelp.at(24));
    assert!(w.get_block(at).unwrap().is_waterlogged());
    for _ in 0..500 {
        if w.get_block(at + IVec3::Y) != Some(Block::WATER) {
            break;
        }
        w.random_tick(at);
    }
    assert_eq!(w.get_block(at + IVec3::Y), Some(Head::Kelp.at(25)));
    assert_eq!(w.get_block(at), Some(ob::KELP_PLANT));
    for _ in 0..500 {
        w.random_tick(at + IVec3::Y);
    }
    assert_eq!(w.get_block(at + IVec3::Y * 2), Some(Block::WATER), "age 25 never grows");
    // Bone meal from the body grows the head at most to 25.
    assert!(w.apply_bone_meal(at));
    assert_eq!(w.get_block(at + IVec3::Y * 2), Some(Head::Kelp.at(25)));
    assert_eq!(w.get_block(at + IVec3::Y), Some(ob::KELP_PLANT));
    // Breaking the tip makes the body below a head of a random age < 25.
    w.set_block(at + IVec3::Y * 2, Block::AIR);
    let (kind, age) = super::plant_ages::head(w.get_block(at + IVec3::Y).unwrap()).unwrap();
    assert_eq!(kind, Head::Kelp);
    assert!(age < MAX_AGE);
    // An aged head's drops are kelp's.
    w.drops.clear();
    w.spill_block(at + IVec3::Y, Head::Kelp.at(9));
    assert!(w.drops.iter().any(|(_, s)| s.item == crate::item::Item::from_block(ob::KELP)));
}

/// Cave vines keep their age through harvesting and bone meal (berries
/// only) and grow down by age.
#[test]
fn cave_vines_keep_their_age() {
    let mut w = world();
    let top = IVec3::new(8, 100, 8);
    w.set_block(top, Block::STONE);
    let at = top - IVec3::Y;
    w.set_block(at, Head::CaveVines { berries: true }.at(7));
    assert_eq!(w.get_block(at).unwrap().emission(), 14);
    assert!(w.harvest(at));
    assert_eq!(w.get_block(at), Some(Head::CaveVines { berries: false }.at(7)));
    assert!(w.apply_bone_meal(at));
    assert_eq!(w.get_block(at), Some(Head::CaveVines { berries: true }.at(7)));
    assert!(!w.apply_bone_meal(at), "berries already");
    for _ in 0..2000 {
        if w.get_block(at - IVec3::Y) != Some(Block::AIR) {
            break;
        }
        w.random_tick(at);
    }
    let (kind, age) = super::plant_ages::head(w.get_block(at - IVec3::Y).unwrap()).unwrap();
    assert!(matches!(kind, Head::CaveVines { .. }));
    assert_eq!(age, 8);
    assert_eq!(w.get_block(at), Some(ob::CAVE_VINES_PLANT_LIT), "the body keeps the head's berries");
    // Without the ceiling the run drops one segment per tick.
    w.drops.clear();
    w.set_block(top, Block::AIR);
    assert_eq!(w.get_block(at), Some(ob::CAVE_VINES_PLANT_LIT));
    assert!(w.drops.is_empty());
    w.tick_block_ticks();
    assert_eq!(w.get_block(at), Some(Block::AIR));
    assert!(w.drops.iter().any(|(_, s)| s.item == crate::item::Item::GLOW_BERRIES));
    assert_eq!(w.get_block(at - IVec3::Y), Some(kind.at(age)));
    w.tick_block_ticks();
    assert_eq!(w.get_block(at - IVec3::Y), Some(Block::AIR));
}

/// `SnowyBlock`: grass, podzol and mycelium follow `#snow` above them.
#[test]
fn podzol_and_mycelium_turn_snowy_under_snow() {
    let mut w = world();
    for (i, plain) in [Block::GRASS, ob::PODZOL, ob::MYCELIUM].into_iter().enumerate() {
        let p = IVec3::new(2 + i as i32 * 2, 80, 2);
        w.set_block(p, plain);
        w.set_block(p + IVec3::Y, ob::SNOW_LAYER);
        let snowy = super::snowy::with_snowy(plain, true);
        assert_ne!(snowy, plain);
        assert_eq!(w.get_block(p), Some(snowy), "{plain:?} under snow");
        assert_eq!(snowy.base(), if plain == Block::GRASS { Block::SNOWY_GRASS.base() } else { plain });
        w.set_block(p + IVec3::Y, Block::AIR);
        assert_eq!(w.get_block(p), Some(plain), "{plain:?} uncovered");
        w.set_block(p + IVec3::Y, Block::SNOW);
        assert_eq!(w.get_block(p), Some(snowy), "{plain:?} under a snow block");
    }
    // Snowy podzol and mycelium are drawn as the snowy grass block.
    assert_eq!(super::snowy::SNOWY_PODZOL.info().tex, Block::SNOWY_GRASS.info().tex);
    assert_eq!(super::snowy::SNOWY_MYCELIUM.info().tex, Block::SNOWY_GRASS.info().tex);
}

/// Beds keep their facing: the partner is found by it, and the original
/// states still find theirs beside them.
#[test]
fn beds_find_their_other_half_by_facing() {
    let mut w = world();
    for y in [69, 79] {
        for x in 0..10 {
            for z in 0..10 {
                w.set_block(IVec3::new(x, y, z), Block::STONE);
            }
        }
    }
    let foot = IVec3::new(4, 70, 4);
    assert!(w.place_colored_bed(foot, IVec3::X, crate::color::DyeColor::Blue));
    let head = foot + IVec3::X;
    assert_eq!(super::bed_facing::facing(w.get_block(foot).unwrap()), Some(Facing::East));
    assert_eq!(w.bed_partner(foot, w.get_block(foot).unwrap()), Some(head));
    assert_eq!(w.bed_partner(head, w.get_block(head).unwrap()), Some(foot));
    // A foot of the same colour beside the head doesn't confuse it.
    w.set_block(head + IVec3::Z, super::bed_facing::bed(crate::color::DyeColor::Blue, false, Facing::North));
    assert_eq!(w.bed_partner(head, w.get_block(head).unwrap()), Some(foot));
    // Breaking the head takes the foot.
    w.set_block(head, Block::AIR);
    w.break_bed_partner(head, super::bed_facing::bed(crate::color::DyeColor::Blue, true, Facing::East), false);
    assert_eq!(w.get_block(foot), Some(Block::AIR));
    // The original states.
    let old = IVec3::new(2, 80, 2);
    w.set_block(old, Block::BED_FOOT);
    w.set_block(old + IVec3::Z, Block::BED_HEAD);
    assert_eq!(w.bed_partner(old, Block::BED_FOOT), Some(old + IVec3::Z));
}

/// Generation 9 keeps Java's ages on generated kelp (20-23) and cave vine
/// heads (23-25); generation 8 keeps the age-0 states.
#[test]
fn generation_9_kelp_and_cave_vines_have_javas_ages() {
    use super::biome::Biome;
    use super::chunk::CHUNK_SIZE_I;
    for generation in [Generation::V8, Generation::V9] {
        let g = Generator::with_generation(42, Dimension::Overworld, generation);
        let (mut kelp, mut vines) = (Vec::new(), Vec::new());
        // The chunks round the nearest lush caves and oceans, sea level and
        // the floor below it.
        let mut spots = Vec::new();
        for biome in [Biome::LushCaves, Biome::Ocean, Biome::ColdOcean, Biome::DeepOcean] {
            if let Some(at) = g.nearest_biome(glam::IVec2::ZERO, biome, 20_000) {
                let y = if biome == Biome::LushCaves { at.y } else { super::climate::SEA_LEVEL - 16 };
                spots.push(IVec3::new(at.x, y, at.z));
            }
        }
        for at in spots {
            let c = (at - IVec3::splat(CHUNK_SIZE_I / 2)).div_euclid(IVec3::splat(CHUNK_SIZE_I));
            for d in [IVec3::ZERO, IVec3::X, IVec3::Z, IVec3::ONE, IVec3::new(1, 0, 1), IVec3::Y] {
                g.generate(c + d).for_each_block(|b| match super::plant_ages::head(b) {
                    Some((Head::Kelp, age)) => kelp.push(age),
                    Some((Head::CaveVines { .. }, age)) => vines.push(age),
                    None => {}
                });
            }
        }
        assert!(!kelp.is_empty() && !vines.is_empty(), "{generation:?}: kelp {kelp:?}, cave vines {vines:?}");
        if generation == Generation::V8 {
            assert!(kelp.iter().chain(&vines).all(|&a| a == 0), "{generation:?}");
        } else {
            assert!(kelp.iter().all(|a| (20..=23).contains(a)), "kelp ages {kelp:?}");
            assert!(vines.iter().all(|a| (23..=25).contains(a)), "cave vine ages {vines:?}");
        }
    }
}
