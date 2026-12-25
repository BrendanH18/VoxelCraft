use super::*;
use crate::agent::item_argument;
use crate::item::Item;
use crate::world::double_chest::{self as dc, ChestState, ChestType};
use crate::world::skulls::{self, Kind};
use crate::world::terrain::Generator;
use std::sync::Arc;

fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(42)), Default::default(), 2);
    w.load_test_column(glam::IVec2::ZERO, 0);
    w.set_tile_drops(true);
    w
}

const P: IVec3 = IVec3::new(3, 10, 3);

fn give(arg: &str) -> Stack {
    item_argument::parse(arg).unwrap()
}

/// Places `stack`'s block at `P` as `BlockItem.place` does here.
fn place(w: &mut World, stack: &Stack) {
    let b = stack.item.block().unwrap();
    w.set_block(P, b);
    w.restore_shulker_box_item(P, stack);
    w.apply_item_components(P, stack);
}

/// Mines the block at `P`: removed, then its loot.
fn mine(w: &mut World) -> Vec<Stack> {
    let b = w.get_block(P).unwrap();
    w.drops.clear();
    w.set_block(P, Block::AIR);
    w.spill_block(P, b);
    w.drops.iter().map(|(_, s)| *s).collect()
}

#[test]
fn containers_keep_their_name_and_drop_it() {
    for arg in ["chest", "barrel", "furnace", "hopper", "dropper", "brewing_stand", "beacon", "enchanting_table"] {
        let mut w = world();
        let named = give(&format!("{arg}[custom_name=\"Stash\"]"));
        place(&mut w, &named);
        assert_eq!(w.custom_name(P), Some("Stash"), "{arg}");
        let own: Vec<Stack> = mine(&mut w).into_iter().filter(|s| s.item == named.item).collect();
        assert_eq!(own, [named], "{arg}: `copy_components` of custom_name");
        assert_eq!(w.custom_name(P), None);
    }
    // `blocks/crafter` copies nothing.
    let mut w = world();
    let crafter = give("crafter[custom_name=\"Bench\"]");
    place(&mut w, &crafter);
    assert_eq!(w.custom_name(P), Some("Bench"));
    assert_eq!(mine(&mut w), [Stack::new(crafter.item, 1)]);
}

#[test]
fn waterlogged_chest_keeps_its_name_when_loot_is_evaluated_before_or_after_removal() {
    let named = give(r#"chest[custom_name="Stash"]"#);
    for remove_first in [false, true] {
        let mut w = world();
        place(&mut w, &named);
        assert!(w.fill_waterlogged(P));
        let wet = w.get_block(P).unwrap();
        assert!(wet.is_waterlogged());
        assert_ne!(wet, wet.canonical());
        assert_eq!(w.custom_name(P), Some("Stash"));
        w.drops.clear();
        if remove_first {
            w.set_block(P, Block::AIR);
        }
        w.spill_with_item(P, wet, None);
        assert_eq!(w.drops, [(P, named)], "removed before roll: {remove_first}");
    }
}

#[test]
fn a_chest_lock_stays_on_the_block_but_not_its_drop() {
    let mut w = world();
    let chest = give(r#"chest[lock={items:"stick",components:{"minecraft:custom_name":"Key"}}]"#);
    place(&mut w, &chest);
    let key = Stack { name: StackName::new("Key").unwrap(), ..Stack::new(Item::STICK, 1) };
    assert!(w.may_unlock(P, Some(&key), false));
    assert!(!w.may_unlock(P, Some(&Stack::new(Item::STICK, 1)), false));
    assert!(!w.may_unlock(P, None, false));
    assert!(w.may_unlock(P, None, true), "spectators always open");
    // `blocks/chest` copies only the custom name.
    assert_eq!(mine(&mut w), [Stack::new(chest.item, 1)]);
    // An empty lock is `NO_LOCK`: nothing is kept.
    place(&mut w, &give("chest[lock={}]"));
    assert_eq!(w.kept(P), Kept::default());
}

#[test]
fn shulker_boxes_carry_name_lock_and_contents() {
    let mut w = world();
    let mut slots = [None; crate::world::chest::SLOTS];
    slots[4] = Some(Stack::new(Item::DIAMOND, 7));
    let boxed = crate::content::shulker_box::with_contents(
        give(r#"shulker_box[custom_name="Kit",lock={items:"stick"}]"#),
        &slots,
    );
    place(&mut w, &boxed);
    assert!(!w.may_unlock(P, None, false));
    assert_eq!(mine(&mut w), [boxed]);
    // Creative breaking a box that holds something drops it whole too.
    place(&mut w, &boxed);
    let b = w.get_block(P).unwrap();
    w.drops.clear();
    w.set_block(P, Block::AIR);
    w.creative_shulker_box_drop(P, b);
    assert_eq!(w.drops, [(P, boxed)]);
}

#[test]
fn heads_keep_names_and_player_heads_their_profile() {
    let mut w = world();
    let zombie = give(r#"zombie_head[custom_name="Bob"]"#);
    place(&mut w, &zombie);
    // Turning and powering keep the block entity.
    let s = skulls::decode(w.get_block(P).unwrap()).unwrap();
    w.set_block(P, skulls::encode(skulls::Skull { powered: true, mount: skulls::Mount::Floor(5), ..s }));
    assert_eq!(w.custom_name(P), Some("Bob"));
    assert_eq!(mine(&mut w), [zombie]);
    let head = give(r#"player_head[custom_name="Trophy",profile={name:"Alex"},note_block_sound="block.chest.locked"]"#);
    assert_eq!(skulls::kind_of_item(head.item), Some(Kind::Player));
    place(&mut w, &head);
    assert_eq!(w.head_note_block_sound(P), Some("minecraft:block.chest.locked"));
    assert_eq!(mine(&mut w), [head]);
    // A different head in the same cell is a new block entity.
    place(&mut w, &head);
    w.set_block(P, skulls::item_block(Kind::Creeper));
    assert_eq!(w.kept(P), Kept::default());
}

#[test]
fn a_wall_head_never_borrows_the_previous_floor_heads_name_for_pack_loot() {
    let mut w = world();
    let head = give(r#"player_head[custom_name="Trophy",profile={name:"Alex"}]"#);
    place(&mut w, &head);
    let wall = skulls::wall(Kind::Player, crate::world::block::Facing::North);
    assert!(w.place_template_block(P, wall, false, false));
    assert_eq!(w.kept(P), Kept::default());
    assert_eq!(w.custom_name_kept(P), None);
    w.apply_item_components(P, &head);
    w.set_block(P, Block::AIR);
    assert_eq!(w.custom_name_kept(P), Some("Trophy"));
    w.spill_block(P, wall);
    assert_eq!(w.drops, [(P, head)]);
}

#[test]
fn a_note_block_under_a_player_head_plays_its_sound() {
    let mut w = world();
    let below = P - IVec3::Y;
    w.set_block(below, crate::world::gadgets::note(0, false));
    place(&mut w, &give(r#"player_head[note_block_sound="entity.pig.ambient"]"#));
    w.notes.clear();
    w.cycle_note_by(below, w.get_block(below).unwrap(), crate::world::vibration::EventSource::NONE);
    assert_eq!(w.custom_notes, [(below, "minecraft:entity.pig.ambient")]);
    assert!(w.notes.is_empty());
}

#[test]
fn double_chests_show_the_right_halfs_name_then_the_left_halfs() {
    let mut w = world();
    let half = |ty| {
        dc::block(ChestState { kind: dc::Kind::Plain, facing: crate::world::block::Facing::North, ty, wet: false })
    };
    // Facing north, the left half's partner is east (`connected`).
    let (left, right) = (P, P + IVec3::X);
    w.set_block(left, half(ChestType::Left));
    w.set_block(right, half(ChestType::Right));
    assert_eq!(w.chest_partner(left), Some(right));
    assert_eq!(w.container_display_name(left, "Chest"), "Large Chest");
    w.apply_item_components(left, &give(r#"chest[custom_name="West"]"#));
    assert_eq!(w.container_display_name(right, "Chest"), "West");
    w.apply_item_components(right, &give(r#"chest[custom_name="East"]"#));
    assert_eq!(w.container_display_name(left, "Chest"), "East");
    // Either half's lock keeps both shut.
    w.apply_item_components(left, &give(r#"chest[lock={items:"stick"}]"#));
    assert!(!w.may_unlock(right, None, false));
    assert!(w.may_unlock(right, Some(&Stack::new(Item::STICK, 1)), false));
    w.lock_refused(right);
    assert_eq!(w.lock_sounds, [right.as_dvec3() + glam::DVec3::new(0.0, 0.5, 0.5)]);
}

#[test]
fn a_styled_container_name_survives_reload_and_mining_with_a_plain_legacy_fallback() {
    let named = give(r#"barrel[custom_name={text:"Seeds",color:"gold"}]"#);
    assert!(named.name.styled_json().is_some());
    let mut placed = world();
    place(&mut placed, &named);
    let saved = placed.kept_to_string();
    let mut other = world();
    other.set_block(P, Block::BARREL);
    other.load_kept(&saved);
    assert_eq!(other.kept(P).name, named.name);
    let drops = mine(&mut other);
    assert_eq!(drops.iter().find(|s| s.item == named.item).unwrap().name, named.name);

    let old = serde_json::json!([[P.to_array(), "Seeds", null]]).to_string();
    let mut legacy = world();
    legacy.load_kept(&old);
    assert_eq!(legacy.custom_name(P), Some("Seeds"));
    assert_eq!(legacy.kept_to_string(), old);
}

#[test]
fn kept_components_save_and_reload() {
    let mut w = world();
    place(&mut w, &give(r#"barrel[custom_name="Seeds",lock={count:{min:2}}]"#));
    let saved = w.kept_to_string();
    let mut other = world();
    other.set_block(P, w.get_block(P).unwrap());
    other.load_kept(&saved);
    assert_eq!(other.kept(P), w.kept(P));
    assert_eq!(other.custom_name(P), Some("Seeds"));
    assert!(!other.may_unlock(P, Some(&Stack::new(Item::STICK, 1)), false));
    assert!(other.may_unlock(P, Some(&Stack::new(Item::STICK, 2)), false));
    // Malformed rows are skipped.
    other.load_kept("[[[1,2],\"x\",null],7,[[0,0,0],null,\"!!\"]]");
    assert_eq!(other.kept(IVec3::ZERO), Kept::default());
}
