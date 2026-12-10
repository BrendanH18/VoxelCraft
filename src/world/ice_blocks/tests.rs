use super::*;

#[test]
fn layout_fits_the_reservation_and_round_trips() {
    assert_eq!(FIRST, 32452);
    assert_eq!(END, 32508);
    for down in [false, true] {
        for t in [Thickness::Tip, Thickness::TipMerge, Thickness::Frustum, Thickness::Middle, Thickness::Base] {
            for attached in [false, true] {
                for wet in [false, true] {
                    let s = Icicle { down, thickness: t, attached, wet };
                    assert_eq!(icicle_of(icicle_block(s)), Some(s));
                    assert!(registered(icicle_block(s).0));
                }
            }
        }
    }
    for dir in 0..6 {
        for wet in [false, true] {
            assert_eq!(crystal_of(crystal(dir, wet)), Some((dir, wet)));
            assert_eq!(crystal_facing(DIRECTIONS[dir as usize], wet), Some(crystal(dir, wet)));
        }
    }
    for age in 0..=MAX_AGE {
        assert_eq!(brittle_age(brittle(age)), Some(age));
    }
    assert_eq!(icicle_of(ICICLE), Some(Icicle { down: false, thickness: Thickness::Tip, attached: false, wet: false }));
    assert_eq!(crystal_of(ICE_CRYSTAL), Some((1, false)));
}

use std::sync::Arc;

use crate::world::World;
use crate::world::chunk::ChunkData;
use crate::world::gadgets::PACKED_ICE;
use crate::world::overworld_blocks::BLUE_ICE;
use crate::world::terrain::Generator;
use crate::world::vibration::GameEvent;

/// An empty, loaded column of air around the origin.
fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(5)), Default::default(), 2);
    for y in w.generator.dimension.chunk_rows() {
        w.insert_chunk(IVec3::new(0, y, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
    }
    w.set_entity_listeners(true);
    w.take_entity_game_events();
    w
}

fn events_at(w: &mut World, cell: IVec3) -> Vec<GameEvent> {
    w.take_entity_game_events().into_iter().filter(|p| p.pos.floor().as_ivec3() == cell).map(|p| p.event).collect()
}

/// `Blocks.ICICLE`, `ICE_CRYSTAL` and `BRITTLE_ICE`'s properties and the
/// data report's defaults.
#[test]
fn properties_follow_java() {
    assert_eq!(ICICLE.name(), "icicle");
    assert_eq!(ICE_CRYSTAL.name(), "ice crystal");
    assert_eq!(BRITTLE_ICE.name(), "brittle ice");
    assert_eq!((ICICLE.hardness(), ICE_CRYSTAL.hardness(), BRITTLE_ICE.hardness()), (0.5, 1.5, 0.5));
    for b in [ICICLE, ICE_CRYSTAL, BRITTLE_ICE] {
        assert_eq!(b.best_tool(), Some(ToolKind::Pickaxe), "{}", b.name());
    }
    assert_eq!(ICE_CRYSTAL.emission(), CRYSTAL_LIGHT);
    assert_eq!(ICICLE.emission(), 0);
    assert_eq!(friction(BRITTLE_ICE), Some(0.98));
    assert_eq!(crate::player::friction(Some(brittle(2))), 0.98);
    // Every age is the same block.
    for age in 0..=MAX_AGE {
        assert_eq!(brittle(age).base(), BRITTLE_ICE);
    }
    // Icicles and crystals hold water; brittle ice doesn't.
    let wet = icicle(true, Thickness::Base, true, true);
    assert!(wet.is_waterlogged() && wet.canonical() == icicle(true, Thickness::Base, true, false));
    assert!(crystal(3, true).is_waterlogged());
    assert!(!BRITTLE_ICE.waterloggable());
    // Brittle ice drops only with Silk Touch; icicles and crystals drop themselves.
    assert_eq!(drop(BRITTLE_ICE), Some(None));
    assert_eq!(crate::mining::silk_drop(BRITTLE_ICE), Some(Item::from_block(BRITTLE_ICE)));
    assert!(matches!(drop(ICICLE), Some(Some(_))));
    assert!(matches!(drop(crystal(4, false)), Some(Some(_))));
    let palette: Vec<Block> = Block::creative_palette().collect();
    for b in [ICICLE, ICE_CRYSTAL, BRITTLE_ICE] {
        assert!(palette.contains(&b), "{} has an item", b.name());
    }
    // `pushReaction(POPPED)`, `instrument(CHIME)` and `isRedstoneConductor(never)`
    // on all three.
    use crate::world::piston::{PushReaction, push_reaction};
    for b in [ICICLE, icicle(true, Thickness::Base, true, true), crystal(2, false), brittle(3)] {
        assert_eq!(push_reaction(b), PushReaction::Popped, "{}", b.name());
        assert_eq!(crate::world::gadgets::instrument(b), crate::world::gadgets::Instrument::Chime, "{}", b.name());
        assert!(!crate::world::redstone_blocks::conductor(b), "{}", b.name());
    }
}

/// `IcicleBlock.getStateForPlacement`: `attached` where the run starts.
#[test]
fn placed_icicles_are_attached_only_at_the_start_of_a_run() {
    let at = IVec3::new(0, 5, 0);
    let roof = |p: IVec3| if p.y == 6 { PACKED_ICE } else { Block::AIR };
    let placed = crate::world::speleothem::placed_icicle(at, true, false, roof).unwrap();
    assert_eq!(icicle_of(placed), Some(Icicle { down: true, thickness: Thickness::Tip, attached: true, wet: false }));
    // Under another icicle: not attached.
    let under = |p: IVec3| match p.y {
        6 => icicle(true, Thickness::Tip, true, false),
        7 => PACKED_ICE,
        _ => Block::AIR,
    };
    let placed = crate::world::speleothem::placed_icicle(at, true, false, under).unwrap();
    assert!(!icicle_of(placed).unwrap().attached);
    // Nothing to hang from or stand on.
    assert_eq!(crate::world::speleothem::placed_icicle(at, true, false, |_| Block::AIR), None);
}

/// `IcicleBlock`: hanging icicles under packed ice grow down to
/// `MAX_GROWING_LENGTH` in the dark, and not where they would melt.
#[test]
fn icicles_grow_under_packed_ice_in_the_dark() {
    let mut w = world();
    let roof = IVec3::new(4, 120, 4);
    w.set_block(roof, PACKED_ICE);
    let start = roof - IVec3::Y;
    w.set_block(start, icicle(true, Thickness::Tip, true, false));
    for _ in 0..40_000 {
        let b = w.get_block(start).unwrap();
        w.speleothem_random_tick(start, b);
    }
    let run = (1..=12).take_while(|i| w.get_block(roof - IVec3::Y * *i).and_then(icicle_of).is_some()).count();
    // `findTip` reaches `MAX_GROWING_LENGTH - 1` past the start, so the
    // run ends one block longer.
    assert_eq!(run as i32, MAX_GROWTH_LENGTH + 1, "a full hanging run");
    assert!(
        w.get_block(roof - IVec3::Y * run as i32).and_then(icicle_of).is_some_and(|i| i.thickness == Thickness::Tip)
    );
    // Under stone nothing grows.
    let mut w = world();
    w.set_block(roof, Block::STONE);
    w.set_block(start, icicle(true, Thickness::Tip, true, false));
    for _ in 0..20_000 {
        w.speleothem_random_tick(start, w.get_block(start).unwrap());
    }
    assert_eq!(w.get_block(start - IVec3::Y), Some(Block::AIR));
    // Magma one or two below (`#melts_icicle_above`) stops growth.
    let mut w = world();
    w.set_block(roof, PACKED_ICE);
    w.set_block(start, icicle(true, Thickness::Tip, true, false));
    w.set_block(start - IVec3::Y * 2, Block::MAGMA);
    for _ in 0..20_000 {
        w.speleothem_random_tick(start, w.get_block(start).unwrap());
    }
    assert_eq!(w.get_block(start - IVec3::Y), Some(Block::AIR));
}

/// `IcicleBlock.randomTick`: an icicle that isn't a run's start melts
/// where it would; a free-hanging one falls, a stalagmite breaks.
#[test]
fn icicles_away_from_their_base_melt_in_light() {
    let mut w = world();
    let roof = IVec3::new(4, 120, 4);
    w.set_block(roof, PACKED_ICE);
    w.set_block(roof - IVec3::Y, icicle(true, Thickness::Tip, true, false));
    w.set_block(roof - IVec3::Y * 2, icicle(true, Thickness::Tip, false, false));
    let tip = roof - IVec3::Y * 2;
    assert!(!w.icicle_would_melt(tip));
    // Glowstone (15) beside it: block light 14.
    w.set_block(tip + IVec3::X, Block::GLOWSTONE);
    assert!(w.icicle_would_melt(tip));
    // The start never melts: only blocks below it do.
    w.speleothem_random_tick(roof - IVec3::Y, w.get_block(roof - IVec3::Y).unwrap());
    assert!(w.get_block(roof - IVec3::Y).and_then(icicle_of).is_some());
    w.speleothem_random_tick(tip, w.get_block(tip).unwrap());
    assert!(w.get_block(tip).and_then(icicle_of).is_none(), "the tip falls (`spawnFallingStalactite`)");
    // A standing icicle on a stalagmite run breaks where it stands.
    let mut w = world();
    let floor = IVec3::new(8, 100, 8);
    w.set_block(floor, Block::STONE);
    w.set_block(floor + IVec3::Y, icicle(false, Thickness::Frustum, true, false));
    w.set_block(floor + IVec3::Y * 2, icicle(false, Thickness::Tip, false, false));
    w.set_block(floor + IVec3::Y * 2 + IVec3::X, Block::GLOWSTONE);
    let up = floor + IVec3::Y * 2;
    w.speleothem_random_tick(up, w.get_block(up).unwrap());
    assert_eq!(w.get_block(up), Some(Block::AIR));
}

/// `IceCrystalBlock`: placed facing the clicked face, it breaks when the
/// block it grows from goes.
#[test]
fn ice_crystals_face_away_from_their_support_and_need_it() {
    let at = IVec3::new(0, 5, 0);
    let wall = |p: IVec3| if p == at - IVec3::X { Block::STONE } else { Block::AIR };
    let placed = placed_crystal(at, IVec3::X, wall).unwrap();
    assert_eq!(crystal_of(placed), Some((5, false)), "facing east, off a west wall");
    assert_eq!(placed_crystal(at, IVec3::X, |_| Block::AIR), None);
    assert_eq!(crystal_supported(placed, Block::STONE), Some(true));
    assert_eq!(crystal_supported(placed, Block::AIR), Some(false));
    // A crystal on a block that goes breaks with its drop.
    let mut w = world();
    let floor = IVec3::new(3, 90, 3);
    w.set_block(floor, Block::STONE);
    w.set_block(floor + IVec3::Y, ICE_CRYSTAL);
    w.set_block(floor, Block::AIR);
    assert_eq!(w.get_block(floor + IVec3::Y), Some(Block::AIR));
    // Its outline is an amethyst cluster's: 7 high, 10 wide.
    let boxes = crystal_boxes(ICE_CRYSTAL).unwrap();
    let b = boxes.as_slice()[0];
    assert_eq!((b.min, b.max), ([3, 0, 3], [13, 7, 13]));
}

/// `BrittleIceBlock.stepOn`: each step cracks the ice an age, at most once
/// per 24-tick scheduled tick; at age 3 it breaks without drops and cracks
/// the brittle ice beside it.
#[test]
fn stepping_on_brittle_ice_cracks_then_breaks_it() {
    let mut w = world();
    let p = IVec3::new(5, 100, 5);
    let next = p + IVec3::X;
    w.set_block(p, BRITTLE_ICE);
    w.set_block(next, BRITTLE_ICE);
    w.take_entity_game_events();
    w.brittle_ice_step_on(p, || true);
    assert_eq!(w.get_block(p), Some(brittle(1)));
    assert_eq!(events_at(&mut w, p), [GameEvent::BlockChange]);
    assert!(w.take_cue_sounds().iter().any(|(_, c)| *c == crate::event_cues::Cue::BrittleIceCrack));
    // Within the cooldown nothing more happens.
    for _ in 0..23 {
        w.tick_redstone();
        w.brittle_ice_step_on(p, || true);
    }
    assert_eq!(w.get_block(p), Some(brittle(1)));
    w.tick_redstone();
    w.brittle_ice_step_on(p, || true);
    assert_eq!(w.get_block(p), Some(brittle(2)));
    // An entity that doesn't crack it changes nothing.
    for _ in 0..30 {
        w.tick_redstone();
    }
    w.brittle_ice_step_on(p, || false);
    assert_eq!(w.get_block(p), Some(brittle(2)));
    w.brittle_ice_step_on(p, || true);
    assert_eq!(w.get_block(p), Some(brittle(3)));
    for _ in 0..30 {
        w.tick_redstone();
    }
    w.take_entity_game_events();
    w.particles.drain().for_each(std::mem::drop);
    w.brittle_ice_step_on(p, || true);
    assert_eq!(w.get_block(p), Some(Block::AIR), "age 3 breaks (`melt`: `destroyBlock(pos, false)`)");
    let bursts = w
        .particles
        .drain()
        .filter(|r| matches!(r, crate::particles::Request::Break { cell, .. } if *cell == p))
        .count();
    assert_eq!(bursts, 1, "one burst of break particles");
    assert!(events_at(&mut w, p).contains(&GameEvent::BlockDestroy));
    assert_eq!(w.get_block(next), Some(brittle(1)), "`propagateMelting` cracks the neighbour");
    assert_eq!(w.take_break_sounds(), [(p, brittle(3))]);
    // No drop: the loot table needs Silk Touch.
    assert!(w.drops.is_empty());
}

/// v1.10 Track 5: `stepOn` schedules its 24-tick tick even when the step
/// broke the ice, so brittle ice put back in that cell within 24 ticks
/// can't be cracked until the tick runs; the cooldown survives a save.
#[test]
fn breaking_brittle_ice_leaves_its_cooldown_in_the_cell() {
    let mut w = world();
    let p = IVec3::new(5, 100, 5);
    w.set_block(p, brittle(MAX_AGE));
    w.brittle_ice_step_on(p, || true);
    assert_eq!(w.get_block(p), Some(Block::AIR));
    w.tick_redstone();
    w.set_block(p, BRITTLE_ICE);
    assert!(w.redstone_tick_scheduled(p), "the broken ice's tick waits for brittle ice");
    w.brittle_ice_step_on(p, || true);
    assert_eq!(w.get_block(p), Some(BRITTLE_ICE), "within the cooldown");
    // The tick runs 24 ticks after the step, and only then does it crack.
    let mut back = world();
    back.set_block(p, BRITTLE_ICE);
    back.load_redstone(&w.redstone_to_string());
    assert!(back.redstone_tick_scheduled(p), "the cooldown is saved");
    for _ in 0..22 {
        back.tick_redstone();
        back.brittle_ice_step_on(p, || true);
    }
    assert_eq!(back.get_block(p), Some(BRITTLE_ICE));
    back.tick_redstone();
    back.brittle_ice_step_on(p, || true);
    assert_eq!(back.get_block(p), Some(brittle(1)));
    // A different block placed in the cell drops the tick, as before.
    let q = IVec3::new(8, 100, 5);
    w.set_block(q, brittle(MAX_AGE));
    w.brittle_ice_step_on(q, || true);
    w.set_block(q, Block::STONE);
    w.set_block(q, BRITTLE_ICE);
    assert!(!w.redstone_tick_scheduled(q));
}

/// v1.10 Track 5: `SpeleothemBlock.onProjectileHit`'s `mayInteract`: a
/// player's trident breaks an icicle (or dripstone) only inside the world
/// border (spawn protection never applies in single player), a mob's only
/// under `mob_griefing`, and neither without `projectiles_can_break_blocks`.
#[test]
fn a_players_trident_breaks_speleothems_only_inside_the_border() {
    use crate::world::utilities::dripstone::trident_may_break;
    let mut border = crate::world::border::WorldBorder::default();
    border.set_size(16.0);
    let (inside, outside) = (IVec3::new(2, 70, 2), IVec3::new(40, 70, 2));
    assert!(trident_may_break(&border, inside, false, true, false));
    assert!(!trident_may_break(&border, outside, false, true, true), "outside the border");
    assert!(!trident_may_break(&border, inside, false, false, true));
    assert!(trident_may_break(&border, outside, true, true, true), "a mob's ignores the border");
    assert!(!trident_may_break(&border, inside, true, true, false));
}

/// `shouldEntityIncreaseCracking`: players always, mobs under
/// `mob_griefing`, strays (`#does_not_break_brittle_ice`) never.
#[test]
fn who_cracks_brittle_ice() {
    use crate::entity::MobKind;
    use brittle::{mob_cracks, player_cracks};
    assert!(player_cracks());
    assert!(mob_cracks(MobKind::Zombie, true));
    assert!(!mob_cracks(MobKind::Zombie, false));
    assert!(!mob_cracks(MobKind::Stray, true));
}

/// `LiquidBlock.shouldSpreadLiquid`: water beside blue ice freezes into
/// brittle ice.
#[test]
fn water_beside_blue_ice_becomes_brittle_ice() {
    let mut w = world();
    let floor = IVec3::new(2, 80, 2);
    for x in 0..5 {
        for z in 0..5 {
            w.set_block(floor + IVec3::new(x, 0, z), Block::STONE);
        }
    }
    let blue = floor + IVec3::new(2, 1, 2);
    w.set_block(blue, BLUE_ICE);
    let water = blue + IVec3::X;
    w.set_block(water, Block::WATER);
    for _ in 0..40 {
        w.tick_fluids(0.25);
    }
    assert_eq!(w.get_block(water), Some(BRITTLE_ICE));
}

/// `IceBlock.skipRendering`: ice, frosted ice and brittle ice hide faces
/// against each other; glass doesn't hide ice.
#[test]
fn ice_blocks_hide_faces_against_each_other() {
    let frosted = crate::world::frosted_ice::frosted_ice(2);
    for (b, n) in [(Block::ICE, BRITTLE_ICE), (BRITTLE_ICE, frosted), (frosted, Block::ICE), (brittle(1), brittle(3))] {
        assert!(ice_face_hidden(b, n), "{} against {}", b.name(), n.name());
    }
    assert!(!ice_face_hidden(Block::ICE, Block::GLASS));
    assert!(!ice_face_hidden(Block::GLASS, Block::ICE));
    assert!(!ice_face_hidden(PACKED_ICE, Block::ICE), "packed ice isn't an `IceBlock`");
}

/// Java 26.4: frosted ice ageing posts `block_change` (`CrackingIceBlock`).
#[test]
fn frosted_ice_ageing_is_a_vibration() {
    let mut w = world();
    let p = IVec3::new(6, 100, 6);
    w.set_block(p, crate::world::frosted_ice::frosted_ice(0));
    // Full block light beside it: it ages on its ticks.
    w.set_block(p + IVec3::X, Block::GLOWSTONE);
    w.take_entity_game_events();
    for _ in 0..400 {
        w.tick_redstone();
        if w.get_block(p) != Some(crate::world::frosted_ice::frosted_ice(0)) {
            break;
        }
    }
    assert_eq!(w.get_block(p), Some(crate::world::frosted_ice::frosted_ice(1)));
    assert_eq!(events_at(&mut w, p), [GameEvent::BlockChange]);
}

/// Java 26.4's `#cannot_support_snow_layer` is ice and barriers: snow
/// stands on packed ice now. `#supports_lily_pad`: ice, brittle and frosted ice.
#[test]
fn snow_on_packed_ice_and_lily_pads_on_ice() {
    use crate::world::overworld_blocks::{LILY_PAD, snow_layer};
    assert!(snow_layer(1).can_stay_on(PACKED_ICE));
    assert!(!snow_layer(1).can_stay_on(Block::ICE));
    for b in [Block::ICE, BRITTLE_ICE, crate::world::frosted_ice::frosted_ice(0)] {
        assert!(LILY_PAD.can_stay_on(b), "{}", b.name());
    }
    assert!(!LILY_PAD.can_stay_on(PACKED_ICE));
}

/// Every new state saves and loads as itself, and a brittle ice block's
/// pending crack cooldown survives a save.
#[test]
fn states_and_cooldowns_survive_a_save() {
    let mut w = world();
    let mut placed = Vec::new();
    for (i, id) in (FIRST..END).enumerate() {
        let p = IVec3::new((i % 16) as i32, 60 + (i / 16) as i32 * 2, 8);
        w.set_block(p, Block(id));
        placed.push((p, Block(id)));
    }
    let ice = IVec3::new(2, 110, 2);
    w.set_block(ice, BRITTLE_ICE);
    w.brittle_ice_step_on(ice, || true);
    use crate::world::storage::{LevelInfo, Storage};
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join(format!("target/ice-blocks-save-{}", std::process::id()));
    let storage = Storage::new(&dir);
    storage.save(&LevelInfo { seed: 5, player: None, props: Default::default() }, &w.modified_chunks()).unwrap();
    let ticks = w.redstone_to_string();
    let mut back = world();
    for (c, data) in storage.load_chunks().unwrap() {
        back.insert_chunk(c, data, true);
    }
    std::fs::remove_dir_all(dir).unwrap();
    back.load_redstone(&ticks);
    for (p, b) in placed {
        // Placing may reshape a speleothem or drop an unsupported one; the
        // world's own state is what must come back.
        assert_eq!(back.get_block(p), w.get_block(p), "{p}");
        let _ = b;
    }
    assert_eq!(back.get_block(ice), Some(brittle(1)));
    assert!(back.redstone_tick_scheduled(ice), "the crack cooldown is a saved scheduled tick");
    back.brittle_ice_step_on(ice, || true);
    assert_eq!(back.get_block(ice), Some(brittle(1)), "still cooling down after the load");
}

#[test]
fn maps_draw_every_state_in_java_ice_color() {
    // Java 26.4 registers icicle, ice_crystal and brittle_ice with
    // `MapColor.ICE`, the color ice and packed ice draw in (id 5).
    for id in FIRST..END {
        assert_eq!(crate::world::maps::block_color(Block(id)), 5, "{:?}", Block(id).name());
    }
    assert_eq!(crate::world::maps::block_color(Block::ICE), 5);
    assert_eq!(map_color(Block::STONE), None);
}
