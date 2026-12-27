//! v1.2 Track 8: the block states it added survive a real save and a
//! process restart (vines on several faces, aged kelp and cave vine heads,
//! snowy podzol and mycelium, beds with their facing), and the states
//! saved before them load unchanged (one-face vines, age-0 heads, plain
//! podzol, beds without a facing). Also covers the v1.15 map-making states.
use glam::IVec3;
use std::{process::Command, sync::Arc};
use voxelcraft::{
    color::DyeColor,
    world::{
        World, bed_facing,
        block::{Block, Facing},
        chunk::ChunkData,
        copper, gadgets, overworld_blocks as ob,
        plant_ages::{Head, MAX_AGE},
        snowy,
        storage::{LevelInfo, Storage},
        terrain::Generator,
        vines::{self, ALL, UP, bit},
    },
};

const Y: i32 = 146;
const SEAGRASS: IVec3 = IVec3::new(12, Y, 36);
const NOTE: IVec3 = IVec3::new(24, Y, 34);
const CHEST: IVec3 = IVec3::new(22, Y, 34);

/// Every vine mask at its own cell, each face against glass so it holds;
/// then the other states, old and new.
fn states() -> Vec<(IVec3, Block)> {
    let mut out = Vec::new();
    for mask in 1..=ALL {
        out.push((IVec3::new(2 + (mask % 8) as i32 * 4, Y, 2 + (mask / 8) as i32 * 4), vines::vine(mask).unwrap()));
    }
    // Heads in water-free test cells: what is saved is the state.
    for (i, age) in [0, 1, 13, 24, MAX_AGE].into_iter().enumerate() {
        let x = 1 + i as i32 * 2;
        out.push((IVec3::new(x, Y + 3, 20), Head::CaveVines { berries: false }.at(age)));
        out.push((IVec3::new(x, Y + 3, 22), Head::CaveVines { berries: true }.at(age)));
        out.push((IVec3::new(x, Y, 36), Head::Kelp.at(age)));
    }
    out.push((SEAGRASS, ob::TALL_SEAGRASS));
    out.push((SEAGRASS + IVec3::Y, ob::TALL_SEAGRASS_TOP));
    out.push((IVec3::new(20, Y, 20), snowy::SNOWY_PODZOL));
    out.push((IVec3::new(22, Y, 20), snowy::SNOWY_MYCELIUM));
    out.push((IVec3::new(24, Y, 20), ob::PODZOL));
    out.push((NOTE - IVec3::Y, copper::block(copper::Family::Block, copper::Stage::Weathered, 0)));
    out.push((NOTE, gadgets::note(17, false)));
    out.push((CHEST, Block::CHEST));
    out.push((CHEST + IVec3::Y, Block::GLOWSTONE));
    // v1.15: all map-making states including wet partners and orientations.
    use voxelcraft::world::technical_blocks::{FIRST, LAST};
    for id in FIRST..=LAST {
        let i = i32::from(id - FIRST);
        out.push((IVec3::new(i % 32, Y + 8, i / 32), Block(id)));
    }
    out
}

fn supports(mask: u8, at: IVec3) -> Vec<IVec3> {
    let mut out: Vec<IVec3> =
        Facing::ALL.into_iter().filter(|&f| mask & bit(f) != 0).map(|f| at + f.offset()).collect();
    if mask & UP != 0 {
        out.push(at + IVec3::Y);
    }
    out
}

fn beds() -> Vec<(IVec3, Block)> {
    let mut out = Vec::new();
    for (i, f) in Facing::ALL.into_iter().enumerate() {
        let foot = IVec3::new(4 + i as i32 * 5, Y, 28);
        out.push((foot, bed_facing::bed(DyeColor::Lime, false, f)));
        out.push((foot + f.offset(), bed_facing::bed(DyeColor::Lime, true, f)));
    }
    // An original red bed, which keeps no facing.
    out.push((IVec3::new(28, Y, 34), Block::BED_FOOT));
    out.push((IVec3::new(28, Y, 35), Block::BED_HEAD));
    out
}

#[test]
fn block_states_survive_a_process_restart() {
    let path = std::env::temp_dir().join(format!(
        "voxelcraft-block-states-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    for phase in ["write", "read"] {
        let result = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "block_states_worker", "--nocapture"])
            .env("VOXELCRAFT_BLOCK_STATES_DIR", &path)
            .env("VOXELCRAFT_BLOCK_STATES_PHASE", phase)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{phase}: {}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn block_states_worker() {
    let Ok(path) = std::env::var("VOXELCRAFT_BLOCK_STATES_DIR") else { return };
    let storage = Storage::new(path);
    let _lock = storage.lock().unwrap();
    let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
    let all: Vec<(IVec3, Block)> = states().into_iter().chain(beds()).collect();
    if std::env::var("VOXELCRAFT_BLOCK_STATES_PHASE").unwrap() == "write" {
        for x in 0..2 {
            for z in 0..3 {
                world.receive_chunk(IVec3::new(x, 4, z), Arc::new(ChunkData::Uniform(Block::AIR)));
                world.receive_chunk(IVec3::new(x, 5, z), Arc::new(ChunkData::Uniform(Block::AIR)));
            }
        }
        for x in 0..32 {
            for z in 0..40 {
                world.set_block(IVec3::new(x, Y - 1, z), Block::STONE);
                world.set_block(IVec3::new(x, Y + 4, z), Block::STONE);
            }
        }
        for (p, b) in states() {
            if let Some(mask) = vines::faces(b) {
                for s in supports(mask, p) {
                    world.set_block(s, Block::GLASS);
                }
            }
        }
        for &(p, b) in &all {
            world.set_block(p, b);
        }
        for &(p, b) in &all {
            assert_eq!(world.get_block(p), Some(b), "placed at {p}");
        }
        storage
            .save(&LevelInfo { seed: 7, player: None, props: Default::default() }, &world.modified_chunks())
            .unwrap();
    } else {
        for (pos, data) in storage.load_chunks().unwrap() {
            world.receive_chunk(pos, data);
        }
        for &(p, b) in &all {
            assert_eq!(world.get_block(p), Some(b), "loaded at {p}");
        }
        world.set_block(SEAGRASS + IVec3::Y, Block::AIR);
        assert_eq!(world.get_block(SEAGRASS), Some(Block::WATER));
        assert_eq!(world.get_block(SEAGRASS + IVec3::Y), Some(Block::WATER));
        // The original ids alone recover lid clearance and the instrument.
        assert!(world.chest_opens(CHEST));
        assert!(world.strike_note(NOTE));
        assert_eq!(world.notes.pop(), Some((NOTE, 17, gadgets::Instrument::TrumpetWeathered as u8)));
        world.set_block(NOTE - IVec3::Y, Block::OBSIDIAN);
        assert!(world.strike_note(NOTE));
        assert_eq!(world.notes.pop(), Some((NOTE, 17, gadgets::Instrument::BassDrum as u8)));
        // The saved original states mean what they meant: a one-face vine,
        // age-0 heads, a red bed whose head lies beside its foot.
        assert_eq!(vines::faces(ob::VINE), Some(bit(Facing::South)));
        assert_eq!(vines::faces(ob::CEILING_VINE), Some(UP));
        assert_eq!(voxelcraft::world::plant_ages::head(ob::KELP), Some((Head::Kelp, 0)));
        let red = IVec3::new(28, Y, 34);
        assert_eq!(world.bed_partner(red, Block::BED_FOOT), Some(red + IVec3::Z));
        for (p, b) in beds() {
            if let Some(f) = bed_facing::facing(b) {
                let other = if b.is_bed_head() { p - f.offset() } else { p + f.offset() };
                assert_eq!(world.bed_partner(p, b), Some(other), "bed at {p}");
            }
        }
    }
}
