//! Map-making blocks against Java 26.4.1: registry, states, items, uses and
//! the ordinary player paths that place and pick them.
use std::sync::Arc;

use glam::{DVec3, IVec3};
use serde_json::json;
use voxelcraft::{
    agent::item_argument,
    commands::{blocks, tags::block_tagged},
    entity::{Entities, PlayerId},
    inventory::{Stack, stack_from_str, stack_to_string},
    item::{Item, stack_flat_layer},
    rules::{GameMode, GameRules},
    session::{
        PlayerSession,
        interact::{Pick, UseContext, Used},
        mining,
    },
    survival_items::bucket,
    world::{
        World,
        block::{Block, Facing, RenderKind},
        chunk::ChunkData,
        explosion, overworld_blocks as ob,
        piston::{PistonClass, piston_class},
        shape::{self, Above, Box16},
        technical_blocks::{self as map, t},
        terrain::Generator,
    },
};

const P: IVec3 = IVec3::new(8, 146, 4);
const BACK: IVec3 = IVec3::new(9, 146, 4);

fn stack(text: &str) -> Stack {
    let s = item_argument::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"));
    assert_eq!(stack_from_str(&stack_to_string(Some(s))), Some(Some(s)));
    s
}

fn scene(mode: GameMode, held: &str) -> (World, PlayerSession, Entities) {
    let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
    world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    world.set_block(IVec3::new(5, 144, 4), Block::STONE);
    world.set_block(BACK, Block::STONE);
    let mut s = PlayerSession::new(PlayerId::HOST, DVec3::new(5.5, 145., 4.5));
    s.player.on_ground = true;
    s.set_mode(mode);
    s.operator = false;
    s.inventory.slots[0] = Some(stack(held));
    (world, s, Entities::new(7))
}

fn click(s: &mut PlayerSession, w: &mut World, e: &mut Entities, sneaking: bool) -> Option<Used> {
    s.use_held(0, w, e, &UseContext { sneaking, others: &[], spare_block: false }).unwrap().map(|u| u.used)
}

#[test]
fn every_reserved_state_round_trips_and_keeps_its_java_properties() {
    let names = ["barrier", "light", "structure_void", "structure_block", "jigsaw"];
    assert_eq!(map::PALETTE.map(|b| b.0), [32704, 32721, 32738, 32740, 32753]);
    for (name, default) in names.into_iter().zip(map::PALETTE) {
        assert_eq!(Block::from_name(name), Some(default));
        assert_eq!(blocks::state_codec(&json!(name), "block").unwrap(), default);
        let item = Item::from_name(name).unwrap();
        assert_eq!(item.places(), Some(default));
        assert!(item.is_epic());
        assert_eq!(item.max_stack(), 64);
    }
    for id in 32704..=32754 {
        let b = Block(id);
        let props: serde_json::Map<_, _> =
            blocks::properties(b).into_iter().map(|(k, v)| (k.to_owned(), json!(v))).collect();
        let name = blocks::java_id(b);
        assert_eq!(Block::from_name(name), Some(b.base()));
        let state = json!({"id":name, "properties":props});
        assert_eq!(blocks::state_codec(&state, "block").unwrap(), b, "{id}: {state}");
        let solid = !b.is_light() && b != Block::STRUCTURE_VOID;
        let opaque = b.is_structure_block() || b.is_jigsaw();
        let map_color = if opaque {
            22
        } else if b.is_waterlogged() {
            12
        } else {
            0
        };
        assert_eq!(voxelcraft::world::maps::block_color(b), map_color, "{name}");
        assert_eq!(b.kind(), if opaque { RenderKind::Opaque } else { RenderKind::Undrawn });
        assert_eq!(b.is_solid(), solid);
        assert_eq!(b.is_opaque(), opaque);
        assert_eq!(b.is_replaceable(), !solid);
        let collision = shape::collision_or_cube(b, |_| Block::AIR, Block::AIR, Above::NONE);
        assert_eq!(collision.as_slice(), if solid { &[Box16::FULL][..] } else { &[][..] }, "{name}");
        assert_eq!(b.drop(), None);
        assert_eq!(b.hardness(), if b == Block::STRUCTURE_VOID { 0. } else { f32::INFINITY });
        assert_eq!(
            piston_class(b),
            if b == Block::STRUCTURE_VOID { PistonClass::Destroy } else { PistonClass::Immovable }
        );
        assert_eq!(block_tagged("wither_immune", b), b != Block::STRUCTURE_VOID);
        assert_eq!(block_tagged("dragon_immune", b), solid);
        assert_eq!(block_tagged("dragon_transparent", b), b.is_light());
        for tag in ["impermeable", "cannot_support_snow_layer", "blocks_wind_charge_explosions"] {
            assert_eq!(block_tagged(tag, b), b.is_barrier(), "{name}: {tag}");
        }
        if !opaque {
            assert_eq!(b.light_opacity(), u8::from(b.is_waterlogged()));
        }
        let resistance = if opaque {
            3_600_000.0
        } else if b == Block::STRUCTURE_VOID {
            0.0
        } else {
            3_600_000.8
        };
        assert_eq!(explosion::resistance(b), resistance, "{name}");
    }
}

#[test]
fn each_light_level_has_a_sprite_and_two_states() {
    let plain = stack("light");
    for level in 0..16 {
        let s = stack(&format!(r#"light[block_state={{level:"{level}"}}]"#));
        assert_eq!(plain.stacks_with(&s), level == 15);
        let dry = s.apply_block_state(Block::LIGHT);
        let wet = dry.with_water(true);
        assert_eq!((dry.0, wet.0), (32706 + level, 32722 + level));
        assert_eq!(wet.with_water(false), dry);
        assert_eq!(stack_flat_layer(&s), Some(t::LIGHT + level));
        for b in [dry, wet] {
            assert_eq!(b.info().tex, [t::LIGHT + level; 6]);
            assert_eq!(b.emission(), level as u8);
            assert!(shape::outline(b, |_| Block::AIR, Block::AIR).as_slice().is_empty());
        }
    }
    assert_eq!(stack_flat_layer(&plain), Some(t::LIGHT + 15));
    for invalid in ["07", "+7", "-1"] {
        let s = stack(&format!(r#"light[block_state={{level:"{invalid}"}}]"#));
        assert_eq!(s.apply_block_state(Block::LIGHT), Block::LIGHT);
        assert_eq!(stack_flat_layer(&s), stack_flat_layer(&plain));
    }
    assert!(item_argument::parse("light[block_state={level:7}]").is_err());
    let other = stack(r#"light[block_state={level:"16",waterlogged:"true",other:"value"}]"#);
    assert_eq!(other.apply_block_state(Block::LIGHT), Block::LIGHT.with_water(true));
    assert_eq!(stack_flat_layer(&other), Some(t::LIGHT + 15));
    assert!(!other.stacks_with(&plain));
}

#[test]
fn light_uses_the_main_hand_for_crosshair_cycle_pick_and_break() {
    let (mut w, mut s, mut e) = scene(GameMode::Creative, "light");
    let wet = Block::LIGHT.with_water(true);
    w.set_block(P, wet);
    assert_eq!(s.block_target(&w), Some((BACK, IVec3::NEG_X)));
    assert_eq!(s.block_target_with(&w, 0), Some((P, IVec3::NEG_X)));
    assert_eq!(w.outline(P), ([0.; 3], [1.; 3]));
    assert_eq!(s.marker_block(0), Some(Block::LIGHT));
    s.inventory.swap_offhand(0);
    assert_eq!(s.block_target_with(&w, 0), Some((BACK, IVec3::NEG_X)));
    assert_eq!(s.marker_block(0), None);
    s.inventory.swap_offhand(0);
    assert!(click(&mut s, &mut w, &mut e, false).is_some());
    assert_eq!(w.get_block(P), Some(wet), "without permission the click is consumed");
    assert_eq!(w.get_block(P - IVec3::X), Some(Block::AIR));
    s.operator = true;
    for level in 0..=6 {
        assert!(click(&mut s, &mut w, &mut e, false).is_some());
        assert_eq!(w.get_block(P), Some(Block(32722 + level)));
        assert_eq!(w.block_light(P), level as u8);
    }
    assert_eq!(s.inventory.get(0), Some(stack("light")));
    assert_eq!(s.pick_block(0, &w), Some(Pick::Replaced));
    let picked = stack(r#"light[block_state={level:"6"}]"#);
    assert_eq!(s.inventory.get(0), Some(picked), "the level alone, without the water");
    s.inventory.slots.swap(0, 3);
    s.inventory.slots[0] = Some(stack("light"));
    assert_eq!(s.pick_block(0, &w), Some(Pick::Select(3)));
    s.inventory.slots.swap(0, 3);
    assert!(matches!(click(&mut s, &mut w, &mut e, true), Some(Used::Placed(_))));
    assert_eq!(w.get_block(P - IVec3::X), Some(Block(32712)));
    assert_eq!(w.get_block(P), Some(Block(32728)));
    assert!(
        matches!(s.tick_mining(0, &mut w, &mut e, &GameRules::default()), Ok(mining::Outcome::Broken {cell, ..}) if cell == P - IVec3::X)
    );
    assert_eq!(w.get_block(P - IVec3::X), Some(Block::AIR));
}

#[test]
fn structure_void_has_a_small_outline_and_another_block_replaces_it() {
    let (mut w, mut s, mut e) = scene(GameMode::Survival, "structure_void");
    assert!(matches!(click(&mut s, &mut w, &mut e, false), Some(Used::Placed(_))));
    assert_eq!(w.get_block(P), Some(Block::STRUCTURE_VOID));
    assert_eq!(w.outline(P), ([5. / 16.; 3], [11. / 16.; 3]));
    assert_eq!(s.block_target(&w), Some((P, IVec3::NEG_X)));
    s.player.pos.z = 4.1;
    assert_eq!(s.block_target(&w), Some((BACK, IVec3::NEG_X)));
    s.player.pos.z = 4.5;
    assert!(matches!(
        s.tick_mining(0, &mut w, &mut e, &GameRules::default()),
        Ok(mining::Outcome::Broken { cell: P, .. })
    ));
    assert_eq!(w.get_block(P), Some(Block::AIR));
    assert!(e.items.is_empty());
    w.set_block(P, Block::STRUCTURE_VOID);
    s.inventory.slots[0] = Some(stack("stone"));
    s.place_held(0, &mut w, &[]).unwrap();
    assert_eq!(w.get_block(P), Some(Block::STONE));
    s.set_mode(GameMode::Creative);
    s.inventory.slots[0] = Some(stack("structure_void"));
    assert_eq!(s.marker_block(0), None);
}

#[test]
fn barrier_admits_only_creative_buckets_and_never_connects_or_carries_snow() {
    let (mut w, mut s, mut e) = scene(GameMode::Survival, "barrier");
    let wet = Block::BARRIER.with_water(true);
    w.set_block(P, Block::WATER);
    s.place_held(0, &mut w, &[]).unwrap();
    assert_eq!(w.get_block(P), Some(wet));
    assert_eq!(s.block_target(&w), Some((P, IVec3::NEG_X)));
    for b in [Block::BARRIER, wet] {
        assert!(!shape::wall_connects(b, Facing::North));
        assert!(!shape::fence_connects(Block::OAK_FENCE, b, Facing::South));
        assert!(!shape::pane_connects(b));
        assert!(!ob::SNOW_LAYER.can_stay_on(b));
    }
    w.set_block(P + IVec3::Z, ob::SPONGE);
    assert_eq!(w.get_block(P + IVec3::Z), Some(ob::SPONGE));
    assert_eq!(bucket::pick_up(&mut w, P), None, "dispenser");
    s.inventory.slots[0] = Some(stack("bucket"));
    assert_eq!(bucket::use_bucket(&s.player, &mut s.inventory, 0, s.mode, &mut w, &mut e, 5.), None);
    assert_eq!(w.get_block(P), Some(wet));
    s.set_mode(GameMode::Creative);
    assert!(bucket::use_bucket(&s.player, &mut s.inventory, 0, s.mode, &mut w, &mut e, 5.).is_some());
    assert_eq!(w.get_block(P), Some(Block::BARRIER));
    assert_eq!(bucket::empty_at(&mut w, P, Block::WATER, None), None);
    s.set_mode(GameMode::Survival);
    s.inventory.slots[0] = Some(stack("water_bucket"));
    assert!(bucket::use_bucket(&s.player, &mut s.inventory, 0, s.mode, &mut w, &mut e, 5.).is_some());
    assert_eq!(w.get_block(P), Some(Block::BARRIER));
    assert_eq!(w.get_block(P - IVec3::X), Some(Block::WATER), "the pour retries on the hit face");
    w.set_block(P - IVec3::X, Block::AIR);
    s.set_mode(GameMode::Creative);
    s.inventory.slots[0] = Some(stack("water_bucket"));
    assert!(bucket::use_bucket(&s.player, &mut s.inventory, 0, s.mode, &mut w, &mut e, 5.).is_some());
    assert_eq!(w.get_block(P), Some(wet));
    s.inventory.slots[0] = Some(stack("barrier"));
    assert_eq!(s.marker_block(0), Some(Block::BARRIER));
    s.set_mode(GameMode::Survival);
    assert_eq!(s.marker_block(0), None);
}

#[test]
fn fluid_and_item_placement_respect_the_block_state_component() {
    let (mut w, mut s, mut e) = scene(GameMode::Survival, r#"light[block_state={level:"5"}]"#);
    w.set_block(P, Block::WATER);
    s.place_held(0, &mut w, &[]).unwrap();
    assert_eq!(w.get_block(P), Some(Block(32711)), "light uses the dry default even in a source");
    s.inventory.slots[0] = Some(stack("water_bucket"));
    assert!(click(&mut s, &mut w, &mut e, false).is_some());
    assert_eq!(w.get_block(P), Some(Block(32727)));
    assert_eq!(s.inventory.get(0).unwrap().item, Item::BUCKET);
    assert!(click(&mut s, &mut w, &mut e, false).is_some());
    assert_eq!(w.get_block(P), Some(Block(32711)));
    w.set_block(P, Block::WATER);
    s.inventory.slots[0] = Some(stack(r#"barrier[block_state={waterlogged:"false"}]"#));
    s.place_held(0, &mut w, &[]).unwrap();
    assert_eq!(w.get_block(P), Some(Block::BARRIER));
    w.set_block(P, Block::AIR);
    s.inventory.slots[0] = Some(stack(r#"oak_log[block_state={axis:"y"}]"#));
    s.place_held(0, &mut w, &[]).unwrap();
    assert!(blocks::properties(w.get_block(P).unwrap()).contains(&("axis", "y")));
}

#[test]
fn structure_and_jigsaw_require_a_creative_operator() {
    for (name, expected) in [("structure_block", Block::STRUCTURE_BLOCK), ("jigsaw", Block(32751))] {
        let (mut w, mut s, mut e) = scene(GameMode::Creative, name);
        assert!(s.place_held(0, &mut w, &[]).is_err());
        s.operator = true;
        s.set_mode(GameMode::Survival);
        assert!(s.place_held(0, &mut w, &[]).is_err());
        s.set_mode(GameMode::Creative);
        s.place_held(0, &mut w, &[]).unwrap();
        assert_eq!(w.get_block(P), Some(expected));
        s.operator = false;
        assert!(!s.may_break_block(expected, None));
        assert!(s.tick_mining(0, &mut w, &mut e, &GameRules::default()).is_err());
        s.operator = true;
        assert!(matches!(
            s.tick_mining(0, &mut w, &mut e, &GameRules::default()),
            Ok(mining::Outcome::Broken { cell: P, .. })
        ));
    }
}

#[test]
fn jigsaw_uses_the_clicked_face_and_the_players_horizontal_direction() {
    for (face, facing, orientation) in [
        (IVec3::Y, Facing::East, "up_west"),
        (IVec3::NEG_Y, Facing::North, "down_south"),
        (IVec3::Z, Facing::West, "south_up"),
        (IVec3::NEG_X, Facing::North, "west_up"),
    ] {
        let b = map::placed_jigsaw(face, facing);
        assert_eq!(blocks::properties(b), [("orientation", orientation)]);
    }
    for id in 32743..=32754 {
        let textures = Block(id).info().tex;
        for layer in [t::FRONT, t::BACK, t::TOP] {
            assert_eq!(textures.iter().filter(|&&l| l == layer).count(), 1);
        }
    }
    let (mut w, mut s, _) = scene(GameMode::Creative, r#"structure_block[block_state={mode:"corner"}]"#);
    s.operator = true;
    s.place_held(0, &mut w, &[]).unwrap();
    assert_eq!(w.get_block(P), Some(Block(32741)));
}
