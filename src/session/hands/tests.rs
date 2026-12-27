use std::sync::Arc;

use glam::{DVec3, IVec3};

use super::*;
use crate::{
    crafting::Grid,
    entity::{Entities, PlayerId},
    inventory::Inventory,
    rules::GameMode,
    session::interact::{UseContext, Used},
    world::{World, block::Block, chunk::ChunkData, terrain::Generator},
};

const P: IVec3 = IVec3::new(8, 140, 8);

fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
    for x in 0..16 {
        for z in 0..16 {
            w.set_block(IVec3::new(x, P.y - 1, z), Block::STONE);
        }
    }
    w
}

/// A survival player at the chunk's middle, facing +X (yaw 0).
fn session() -> PlayerSession {
    let mut s = PlayerSession::new(PlayerId::HOST, P.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
    s.mode = GameMode::Survival;
    s.player.yaw = 0.0;
    s.player.pitch = 0.0;
    s
}

fn raise(s: &mut PlayerSession, ticks: u32) {
    assert!(s.start_blocking(0, &world()));
    for _ in 0..ticks {
        s.tick_blocking(0, true);
    }
}

fn reported_blocks(s: &PlayerSession) -> Vec<Blow> {
    use crate::session::events::PlayerEvent;
    s.events
        .iter()
        .filter_map(|event| match event {
            PlayerEvent::Trigger(f) if f.trigger == Trigger::EntityHurtPlayer => f.blow,
            _ => None,
        })
        .collect()
}

/// LivingEntity.hurtServer reports a block to ENTITY_HURT_PLAYER with
/// the original hit. A sonic boom bypasses the default shield's damage
/// tag, but a custom blocks_attacks item can intercept it.
#[test]
fn an_intercepted_sting_or_boom_reports_the_actual_block_once() {
    let shield = Stack::new(Item::SHIELD, 1);
    let custom = crate::agent::item_argument::parse("stick[blocks_attacks={}]").unwrap();
    let partial =
        crate::agent::item_argument::parse("stick[blocks_attacks={damage_reductions:[{base:0,factor:0.5}]}]").unwrap();
    for (cause, raised, toward, left) in [
        (Cause::BEE_STING, shield, DVec3::X, Some(0.)),
        (Cause::BEE_STING, shield, DVec3::NEG_X, None),
        (Cause::SONIC_BOOM, shield, DVec3::X, None),
        (Cause::SONIC_BOOM, custom, DVec3::X, Some(0.)),
        (Cause::SONIC_BOOM, partial, DVec3::X, Some(2.5)),
    ] {
        let mut s = session();
        s.inventory.slots[0] = Some(raised);
        raise(&mut s, SHIELD_DELAY);
        s.expect_hit(cause);
        let hit = s.shield_intercept(0, 5., toward);
        assert_eq!(hit.blocked.then_some(hit.left), left, "{cause}");
        assert_eq!(s.vitals.cooling_down(), hit.stopped().then_some(0.), "{cause}");
        assert_eq!(s.vitals.hits_landed(), 0);
        let reports = reported_blocks(&s);
        assert_eq!(reports.len(), usize::from(hit.blocked), "{cause}");
        if hit.blocked {
            assert!(reports[0].blocked);
            assert_eq!(reports[0].damage, cause.kind.id());
            assert_eq!(reports[0].dealt, 5.);
        }
    }
}

#[test]
fn only_a_block_whose_remainder_passes_the_hurt_cooldown_is_reported() {
    let mut s = session();
    s.inventory.slots[0] = Some(
        crate::agent::item_argument::parse("stick[blocks_attacks={damage_reductions:[{base:0,factor:0.5}]}]").unwrap(),
    );
    raise(&mut s, SHIELD_DELAY);
    s.vitals.damage(2., Cause::BEE_STING, false);
    for amount in [4., 6.] {
        s.expect_hit(Cause::ARROW);
        let hit = s.shield_intercept(0, amount, DVec3::X);
        assert!(hit.blocked && hit.silent_block);
    }
    let reports = reported_blocks(&s);
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].dealt, 6.);
    assert_eq!(s.stats.get(crate::session::stats::Custom::DamageBlockedByShield), 30);
}

#[test]
fn another_block_during_the_hurt_cooldown_only_plays_the_disable_sound() {
    use crate::combat_cues::Cue;
    let mut s = session();
    let mut entities = Entities::new(1);
    s.inventory.slots[0] = Some(Stack::new(Item::SHIELD, 1));
    raise(&mut s, SHIELD_DELAY);
    for seconds in [0., 0., 5.] {
        s.expect_hit(Cause::mob("was slain by a vindicator"));
        let hit = s.shield_intercept_by(0, 5., DVec3::X, seconds);
        assert!(hit.stopped());
        s.shield_sounds(hit, &mut entities);
    }
    let cues: Vec<_> = entities.queued_combat_sounds().into_iter().map(|(cue, _)| cue).collect();
    assert_eq!(cues, [Cue::ShieldBlock, Cue::ShieldBreak]);
    assert_eq!(reported_blocks(&s).len(), 1);
}

#[test]
fn a_zero_damage_projectile_must_still_match_the_blockers_damage_types() {
    use crate::session::combat::ZeroHit;
    for (kind, expected) in [("arrow", ZeroHit::Landed), ("thrown", ZeroHit::Blocked)] {
        let mut s = session();
        let item = format!(r#"stick[blocks_attacks={{damage_reductions:[{{type:"{kind}",base:0,factor:1}}]}}]"#);
        s.inventory.slots[0] = Some(crate::agent::item_argument::parse(&item).unwrap());
        raise(&mut s, SHIELD_DELAY);
        let pushes = [Some(knockback::Push::projectile(DVec3::NEG_X)), None];
        assert_eq!(s.zero_hit(Cause::PLAYER_THROWN, pushes, &mut || 0.5), expected);
        let reports = reported_blocks(&s);
        assert_eq!(reports.len(), usize::from(expected == ZeroHit::Blocked));
        assert!(reports.iter().all(|r| r.blocked && r.dealt == 0.));
    }
}

#[test]
fn the_shield_is_a_craftable_336_use_wooden_item_repaired_with_planks() {
    assert_eq!(Item::SHIELD.name(), "shield");
    assert_eq!(Item::SHIELD.max_stack(), 1);
    assert_eq!(Item::SHIELD.durability(), Some(336));
    assert!(crate::enchant::repairs(Item::SHIELD, Block::PLANKS.into()));
    assert!(!crate::enchant::repairs(Item::SHIELD, Item::IRON_INGOT));
    assert!(Item::creative_palette().any(|i| i == Item::SHIELD));
    // Six planks of any kind around an iron ingot.
    for planks in [Block::PLANKS, crate::world::block::Wood::ALL[3].planks()] {
        let mut g = Grid::new(3);
        for i in [0, 2, 3, 4, 5, 7] {
            g.cells[i] = Some(crate::inventory::Stack::new(planks, 1));
        }
        g.cells[1] = Some(crate::inventory::Stack::new(Item::IRON_INGOT, 1));
        assert_eq!(g.result().map(|s| s.item), Some(Item::SHIELD));
    }
    let mut g = Grid::new(3);
    for i in [0, 2, 3, 4, 5, 7] {
        g.cells[i] = Some(crate::inventory::Stack::new(Block::PLANKS, 1));
    }
    assert_eq!(g.result(), None, "no iron, no shield");
}

#[test]
fn swapping_hands_trades_the_stacks_and_saves() {
    let mut s = session();
    s.inventory.slots[2] = Some(Stack::new(Item::SHIELD, 1));
    s.inventory.offhand = Some(Stack::new(Item::TOTEM_OF_UNDYING, 1));
    assert!(s.swap_hands(2));
    assert_eq!(s.inventory.slots[2].map(|x| x.item), Some(Item::TOTEM_OF_UNDYING));
    assert_eq!(s.inventory.offhand.map(|x| x.item), Some(Item::SHIELD));
    // An empty hand swaps with a full one, and back.
    s.inventory.slots[2] = None;
    assert!(s.swap_hands(2));
    assert_eq!(s.inventory.offhand, None);
    assert_eq!(s.inventory.slots[2].map(|x| x.item), Some(Item::SHIELD));

    let mut inv = Inventory::default();
    inv.offhand = Some(Stack::new(Item::SHIELD, 1));
    inv.armor[1] = Some(Stack::new(Item::IRON_INGOT, 1));
    let back = Inventory::deserialize(&inv.serialize()).unwrap();
    assert_eq!(back.offhand, inv.offhand);
    assert_eq!(back.armor, inv.armor);
    // Only an off-hand: the armor fields stay empty.
    let mut only = Inventory::default();
    only.offhand = Some(Stack::new(Item::TOTEM_OF_UNDYING, 1));
    assert_eq!(Inventory::deserialize(&only.serialize()).unwrap().offhand, only.offhand);
    // A save from before the off-hand loads with it empty.
    let mut old = Inventory::default();
    old.armor[0] = Some(Stack::new(Item::IRON_INGOT, 1));
    assert_eq!(Inventory::deserialize(&old.serialize()).unwrap().offhand, None);
    // Dropped on death.
    assert!(inv.take_all().iter().any(|s| s.item == Item::SHIELD));
    assert_eq!(inv.offhand, None);
}

#[test]
fn a_raised_shield_blocks_only_after_the_five_tick_delay() {
    let mut s = session();
    s.inventory.slots[0] = Some(Stack::new(Item::SHIELD, 1));
    assert!(!s.shield_raised() && !s.blocking());
    raise(&mut s, 4);
    assert!(s.shield_raised() && !s.blocking(), "still raising");
    assert_eq!(s.shield_intercept(0, 2.0, DVec3::X), ShieldHit::default());
    s.tick_blocking(0, true);
    assert!(s.blocking());
    assert!(s.using_item(), "raising a shield slows movement like any held use");
    // Releasing lowers it at once.
    s.tick_blocking(0, false);
    assert!(!s.shield_raised());
}

#[test]
fn a_shield_stops_frontal_hits_and_wears_by_one_plus_the_damage() {
    let mut s = session();
    s.inventory.slots[0] = Some(Stack::new(Item::SHIELD, 1));
    raise(&mut s, 6);
    // From the front (+X) and the sides within 90 degrees: blocked.
    assert!(s.shield_intercept(0, 1.0, DVec3::X).blocked);
    assert!(s.shield_intercept(0, 1.0, DVec3::new(1.0, 0.0, 1.0)).blocked);
    // From behind: not.
    assert!(!s.shield_intercept(0, 4.0, DVec3::NEG_X).blocked);
    assert!(!s.shield_intercept(0, 4.0, DVec3::new(-1.0, 0.0, 2.0)).blocked);
    // Straight above or below: no horizontal source, not blocked.
    assert!(!s.shield_intercept(0, 4.0, DVec3::Y).blocked);
    // Below three half-hearts the shield takes no wear; at four it takes five.
    assert_eq!(s.inventory.slots[0].unwrap().damage, 0);
    assert!(s.shield_intercept(0, 4.0, DVec3::X).blocked);
    assert_eq!(s.inventory.slots[0].unwrap().damage, 5);
    // Arrows and blasts arrive with a direction too; creative players lose nothing.
    s.mode = GameMode::Creative;
    s.shield_intercept(0, 20.0, DVec3::X);
    assert_eq!(s.inventory.slots[0].unwrap().damage, 5);
}

#[test]
fn a_worn_out_shield_breaks_and_lowers() {
    let mut s = session();
    s.inventory.slots[0] = Some(Stack { damage: 334, ..Stack::new(Item::SHIELD, 1) });
    raise(&mut s, 6);
    let hit = s.shield_intercept(0, 3.0, DVec3::X);
    assert_eq!(hit, ShieldHit { blocked: true, broke: true, ..ShieldHit::default() });
    assert_eq!(s.inventory.slots[0], None);
    assert!(!s.shield_raised());
}

#[test]
fn an_axe_hit_disables_the_shield_for_five_seconds() {
    let w = world();
    let mut s = session();
    s.inventory.slots[0] = Some(Stack::new(Item::SHIELD, 1));
    raise(&mut s, 6);
    assert!(s.disable_shield());
    assert!(!s.shield_raised());
    assert_eq!(s.shield_cooldown(), DISABLE_TICKS);
    assert!(!s.start_blocking(0, &w), "cannot raise while disabled");
    for _ in 0..DISABLE_TICKS - 1 {
        s.tick_blocking(0, true);
    }
    assert!(!s.start_blocking(0, &w));
    s.tick_blocking(0, true);
    assert_eq!(s.shield_cooldown(), 0);
    assert!(s.start_blocking(0, &w));
    // A lowered shield is not disabled by an axe.
    s.stop_blocking();
    assert!(!s.disable_shield());
    assert_eq!(s.shield_cooldown(), 0);
}

#[test]
fn the_offhand_shield_rises_when_the_main_hand_passes_but_not_over_food() {
    let w = world();
    let mut s = session();
    s.inventory.offhand = Some(Stack::new(Item::SHIELD, 1));
    // Empty hand, a sword, a block: the off-hand shield.
    for main in
        [None, Some(Item::tool(crate::item::ToolKind::Sword, crate::item::Tier::Iron)), Some(Block::STONE.into())]
    {
        s.inventory.slots[0] = main.map(|i| Stack::new(i, 1));
        assert_eq!(s.shield_hand(0, &w), Some(Hand::Off), "{main:?}");
    }
    // Hungry with bread in the main hand: eating wins.
    s.vitals.hunger.food = 10.0;
    s.inventory.slots[0] = Some(Stack::new(Item::BREAD, 1));
    assert_eq!(s.shield_hand(0, &w), None);
    s.inventory.slots[0] = Some(Stack::new(Item::BOW, 1));
    assert_eq!(s.shield_hand(0, &w), None);
    // A shield in the main hand is raised from there.
    s.inventory.slots[0] = Some(Stack::new(Item::SHIELD, 1));
    assert_eq!(s.shield_hand(0, &w), Some(Hand::Main));

    // Raising the off-hand shield, then swapping it away lowers it.
    s.inventory.slots[0] = None;
    raise(&mut s, 6);
    assert!(s.blocking());
    s.inventory.offhand.as_mut().unwrap().damage = 0;
    assert!(s.swap_hands(0));
    assert!(!s.shield_raised());
}

#[test]
fn offhand_shield_wear_lands_on_the_offhand_stack() {
    let mut s = session();
    s.inventory.offhand = Some(Stack::new(Item::SHIELD, 1));
    raise(&mut s, 6);
    assert!(s.shield_intercept(0, 6.0, DVec3::X).blocked);
    assert_eq!(s.inventory.offhand.unwrap().damage, 7);
}

#[test]
fn use_falls_back_to_the_offhand_for_blocks_and_torches() {
    let mut w = world();
    let mut entities = Entities::new(7);
    let mut s = session();
    // Look down at the floor stone, empty main hand, torch in the off-hand.
    s.player.pitch = -std::f32::consts::FRAC_PI_2 + 0.01;
    s.inventory.offhand = Some(Stack::new(Block::TORCH, 3));
    let used =
        s.use_held(0, &mut w, &mut entities, &UseContext { sneaking: false, others: &[], spare_block: false }).unwrap();
    assert!(used.as_ref().is_some_and(|u| u.off_hand), "the use reports the off-hand");
    assert!(matches!(used.map(|u| u.used), Some(Used::Placed(_))));
    assert_eq!(s.inventory.offhand.map(|x| x.count), Some(2));
    assert_eq!(s.inventory.slots[0], None, "the main hand stayed empty");
    let torch =
        (0..16).flat_map(|x| (0..16).map(move |z| IVec3::new(x, P.y, z))).any(|p| w.get_block(p) == Some(Block::TORCH));
    assert!(torch);

    // A main-hand item that does something keeps the click.
    let mut w = world();
    let mut s = session();
    s.player.pitch = -0.7;
    s.inventory.slots[0] = Some(Stack::new(Block::STONE, 3));
    s.inventory.offhand = Some(Stack::new(Block::TORCH, 3));
    let before = s.inventory.offhand;
    let used =
        s.use_held(0, &mut w, &mut entities, &UseContext { sneaking: false, others: &[], spare_block: false }).unwrap();
    assert!(used.is_some_and(|u| !u.off_hand));
    assert_eq!(s.inventory.offhand, before);
    assert_eq!(s.inventory.slots[0].map(|x| x.count), Some(2));
}

#[test]
fn eating_works_from_the_offhand_and_leaves_the_main_hand_alone() {
    let w = world();
    let mut s = session();
    let mut entities = Entities::new(7);
    s.vitals.hunger.food = 5.0;
    let sword = Stack::new(Item::tool(crate::item::ToolKind::Sword, crate::item::Tier::Iron), 1);
    s.inventory.slots[0] = Some(sword);
    s.inventory.offhand = Some(Stack::new(Item::BREAD, 2));
    assert_eq!(s.consumable_in_hands(0, &w), Some(Item::BREAD));
    let mut done = None;
    for _ in 0..40 {
        let step = s.tick_consumption_either(0, true, &w, &mut entities).unwrap();
        if let Some(c) = step.completed {
            done = Some(c);
            break;
        }
    }
    assert_eq!(done.map(|c| c.item), Some(Item::BREAD));
    assert_eq!(s.inventory.slots[0], Some(sword), "the sword never left the main hand");
    assert_eq!(s.inventory.offhand.map(|x| x.count), Some(1));
    assert!(s.vitals.hunger.food > 5.0);
    assert!(!s.consuming());
}

#[test]
fn a_main_hand_shield_or_bow_keeps_the_use_from_offhand_food() {
    let w = world();
    for main in [Item::SHIELD, Item::BOW, crate::weapons::TRIDENT, crate::weapons::spear(crate::item::Tier::Iron)] {
        let mut s = session();
        s.vitals.hunger.food = 5.0;
        s.inventory.slots[0] = Some(Stack::new(main, 1));
        s.inventory.offhand = Some(Stack::new(Item::BREAD, 2));
        assert_eq!(s.consumable_in_hands(0, &w), None, "{main:?}");
        assert!(s.consumption_duration_either(0, &w).is_err(), "{main:?}");
    }
    // An interrupted off-hand meal doesn't keep its claim on the next click.
    let mut s = session();
    let mut entities = Entities::new(7);
    s.vitals.hunger.food = 5.0;
    s.inventory.offhand = Some(Stack::new(Item::BREAD, 2));
    s.tick_consumption_either(0, true, &w, &mut entities).unwrap();
    assert!(s.consuming());
    s.cancel_consumption();
    s.inventory.slots[0] = Some(Stack::new(Item::SHIELD, 1));
    assert_eq!(s.consumable_in_hands(0, &w), None);
}

#[test]
fn a_totem_in_either_hand_undoes_a_lethal_hit_once() {
    for in_off in [false, true] {
        let mut s = session();
        if in_off {
            s.inventory.offhand = Some(Stack::new(Item::TOTEM_OF_UNDYING, 1));
        } else {
            s.inventory.slots[0] = Some(Stack::new(Item::TOTEM_OF_UNDYING, 1));
        }
        s.vitals.damage(100.0, "was slain by a zombie", false);
        assert!(s.vitals.is_dead());
        assert!(s.totem_saves(0));
        assert!(!s.vitals.is_dead());
        assert_eq!(s.vitals.health, 1.0);
        assert!(s.vitals.effects.has(Effect::Regeneration));
        assert!(s.vitals.effects.has(Effect::Absorption));
        assert!(s.vitals.effects.has(Effect::FireResistance));
        assert_eq!(s.inventory.slots[0], None);
        assert_eq!(s.inventory.offhand, None);
    }
    // No totem: death stands. The void ignores one.
    let mut s = session();
    s.vitals.damage(100.0, "was slain by a zombie", false);
    assert!(!s.totem_saves(0));
    let mut s = session();
    s.inventory.offhand = Some(Stack::new(Item::TOTEM_OF_UNDYING, 1));
    s.vitals.damage(100.0, "fell out of the world", false);
    assert!(!s.totem_saves(0));
    assert!(s.inventory.offhand.is_some());
    // `/kill` bypasses it; magic (harming) is an ordinary lethal hit.
    let mut s = session();
    s.inventory.offhand = Some(Stack::new(Item::TOTEM_OF_UNDYING, 1));
    s.vitals.damage(f32::MAX, crate::simulation::damage::Cause::GENERIC_KILL, false);
    assert!(!s.totem_saves(0));
    assert!(s.inventory.offhand.is_some());
    let mut s = session();
    s.inventory.offhand = Some(Stack::new(Item::TOTEM_OF_UNDYING, 1));
    s.vitals.damage(100.0, crate::simulation::survival::CAUSE_MAGIC, false);
    assert!(s.totem_saves(0));
}

#[test]
fn swapping_hands_ends_a_draw() {
    let w = world();
    let mut entities = Entities::new(7);
    let mut s = session();
    s.inventory.slots[0] = Some(Stack::new(Item::BOW, 1));
    s.inventory.offhand = Some(Stack::new(Item::BOW, 1));
    s.inventory.slots[1] = Some(Stack::new(Item::ARROW, 8));
    s.start_draw(0, &w, &mut entities);
    assert!(s.drawing());
    assert!(s.swap_hands(0));
    assert!(!s.drawing(), "the incoming bow starts undrawn");
}

#[test]
fn empty_maps_transform_or_split_in_both_hands_and_creative_keeps_the_blank() {
    for off in [false, true] {
        for (count, creative) in [(1, false), (3, false), (1, true)] {
            let mut w = world();
            let mut e = Entities::new(7);
            let mut s = session();
            if creative {
                s.mode = GameMode::Creative;
            }
            if off {
                s.inventory.offhand = Some(Stack::new(Item::MAP, count));
            } else {
                s.inventory.slots[0] = Some(Stack::new(Item::MAP, count));
            }
            let result = s
                .use_held(0, &mut w, &mut e, &UseContext { sneaking: false, others: &[], spare_block: false })
                .unwrap()
                .unwrap();
            assert_eq!(result.used, Used::MapCreated);
            assert_eq!(result.off_hand, off);
            let blanks = s
                .inventory
                .slots
                .iter()
                .chain(std::iter::once(&s.inventory.offhand))
                .flatten()
                .filter(|s| s.item == Item::MAP)
                .map(|s| s.count as u32)
                .sum::<u32>();
            assert_eq!(blanks, if creative { count as u32 } else { count as u32 - 1 });
            assert_eq!(w.maps.maps.len(), 1);
            let filled = s
                .inventory
                .slots
                .iter()
                .chain(std::iter::once(&s.inventory.offhand))
                .flatten()
                .find(|s| s.item == Item::FILLED_MAP)
                .unwrap();
            assert_eq!(filled.map_id, Some(0));
            assert_eq!(w.maps.maps[&0].center, glam::IVec2::ZERO);
        }
    }
}

#[test]
fn combat_statistics_track_resisted_shield_dealt_and_round_trip() {
    use crate::entity::MobKind;
    use crate::session::stats::{Custom, Stats};
    use crate::simulation::{damage::Cause, effects::Effect};

    let w = world();
    let mut entities = Entities::new(7);
    let mut s = session();

    // 1. `damage_blocked_by_shield`: raise shield for 5 ticks and block a 6.0 hit.
    s.inventory.offhand = Some(Stack::new(Item::SHIELD, 1));
    raise(&mut s, SHIELD_DELAY + 1);
    assert!(s.shield_intercept(0, 6.0, DVec3::X).blocked);
    assert_eq!(s.stats.get(Custom::DamageBlockedByShield), 60);

    // 2. `damage_resisted`, `damage_absorbed`, `damage_taken`:
    // Resistance I (20%) on a 10.0 hit -> 2.0 resisted, 8.0 post-resist;
    // 4.0 absorption -> 4.0 absorbed, 4.0 taken.
    s.vitals.effects.add(Effect::Resistance, 0, 200);
    s.vitals.effects.add(Effect::Absorption, 0, 200);
    s.vitals.hurt(10.0, Cause::mob("slain"), false, |d| d);
    s.settle_effect_hooks(&mut entities);
    assert_eq!(s.stats.get(Custom::DamageResisted), 20);
    assert_eq!(s.stats.get(Custom::DamageAbsorbed), 40);
    assert_eq!(s.stats.get(Custom::DamageTaken), 40);

    // 3. `damage_dealt` (plus `damage_dealt_absorbed` / `damage_dealt_resisted`):
    // Attack a cow in front of the player with an iron sword (6.0 base damage).
    let cow_pos = s.player.pos + DVec3::new(2.0, 0.0, 0.0);
    entities.spawn(MobKind::Cow, cow_pos);
    entities.mobs[0].effects.add(Effect::Resistance, 0, 200);
    entities.mobs[0].effects.add(Effect::Absorption, 0, 200);
    s.player.pitch = -0.35;
    s.inventory.slots[0] = Some(Stack::new(Item::tool(crate::item::ToolKind::Sword, crate::item::Tier::Iron), 1));
    for _ in 0..30 {
        s.tick_attack_strength(0);
    }
    let out = s.attack(0, &w, &mut entities, false).unwrap();
    assert!(matches!(out, crate::session::combat::Outcome::Hit { hurt: true, .. }));
    assert!(s.stats.get(Custom::DamageDealt) > 0, "damage_dealt recorded");
    assert!(s.stats.get(Custom::DamageDealtAbsorbed) > 0, "damage_dealt_absorbed recorded");
    assert!(s.stats.get(Custom::DamageDealtResisted) > 0, "damage_dealt_resisted recorded");

    // 3b. Lethal hit against a 1-HP target with Resistance I credits the full
    // resisted amount (20% of 6.0 = 1.2 = 12 tenths), not clamped to 1 HP.
    let before_resisted = s.stats.get(Custom::DamageDealtResisted);
    entities.mobs.clear();
    entities.spawn(MobKind::Cow, cow_pos);
    entities.mobs[0].health = 1.0;
    entities.mobs[0].effects.add(Effect::Resistance, 0, 200);
    for _ in 0..30 {
        s.tick_attack_strength(0);
    }
    let out = s.attack(0, &w, &mut entities, false).unwrap();
    assert!(matches!(out, crate::session::combat::Outcome::Hit { killed: Some(_), .. }));
    assert_eq!(s.stats.get(Custom::DamageDealtResisted) - before_resisted, 12);

    // 4. Save / reload round trip via `Stats::serialize` and `Stats::parse`.
    let saved = s.stats.serialize();
    let loaded = Stats::parse(&saved);
    assert_eq!(loaded, s.stats);
    assert_eq!(loaded.get(Custom::DamageBlockedByShield), 60);
    assert_eq!(loaded.get(Custom::DamageResisted), 20);
    assert_eq!(loaded.get(Custom::DamageDealt), s.stats.get(Custom::DamageDealt));
    assert_eq!(loaded.get(Custom::DamageDealtAbsorbed), s.stats.get(Custom::DamageDealtAbsorbed));
    assert_eq!(loaded.get(Custom::DamageDealtResisted), s.stats.get(Custom::DamageDealtResisted));
}

/// A LAN guest's guess at `Minecraft.startUseItem`: what it holds up doesn't
/// swing the arm, but a chest opens before any of it.
#[test]
fn a_chest_in_front_takes_the_click_from_the_shield() {
    let mut w = world();
    let mut s = session();
    let sword = Item::tool(crate::item::ToolKind::Sword, crate::item::Tier::Iron);
    s.inventory.slots[0] = Some(Stack::new(sword, 1));
    s.inventory.offhand = Some(Stack::new(Item::SHIELD, 1));
    assert!(s.held_up_by_use(0, &w, false));
    w.set_block(P + IVec3::new(2, 1, 0), Block::CHEST);
    assert!(!s.held_up_by_use(0, &w, false), "opens it, with a swing");
    assert!(s.held_up_by_use(0, &w, true), "sneaking raises the shield");
    // A block in the main hand is placed before the shield is asked.
    s.inventory.slots[0] = Some(Stack::new(Block::STONE, 1));
    assert!(!s.held_up_by_use(0, &w, true));
}

/// Match the host's `use_item_on`. Java 26.4.1's
/// `BlockTransformer.playerHasBlockingItemUseIntent` would let the
/// off-hand shield win while standing. This host transforms either way.
#[test]
fn a_guest_predicts_a_tool_swing_only_where_the_host_can_use_it() {
    use crate::world::{copper, overworld_blocks as ob};
    let mut w = world();
    let mut entities = Entities::new(7);
    let target = P + IVec3::new(2, 1, 0);
    let exposed = copper::block(copper::Family::Block, copper::Stage::Exposed, 0);
    for (tool, block, covered, sneaking, acts) in [
        ("iron_hoe", Block::DIRT, false, false, true),
        ("iron_hoe", Block::DIRT, false, true, true),
        ("iron_hoe", Block::DIRT, true, false, false),
        ("iron_hoe", Block::STONE, false, false, false),
        ("iron_hoe", ob::COARSE_DIRT, false, false, true),
        ("iron_hoe", ob::ROOTED_DIRT, true, false, true),
        ("iron_shovel", ob::PODZOL, false, false, true),
        ("iron_shovel", Block::DIRT, true, false, false),
        ("iron_axe", Block::LOG, false, false, true),
        ("iron_axe", exposed, false, false, true),
        ("iron_axe", Block::STONE, false, false, false),
        ("honeycomb", exposed, false, false, true),
        ("shears", Block::PUMPKIN, false, false, true),
        ("shears", Block::PUMPKIN, false, true, false),
    ] {
        w.set_block(target, block);
        w.set_block(target + IVec3::Y, if covered { Block::STONE } else { Block::AIR });
        let mut s = session();
        s.inventory.slots[0] = Some(give(tool));
        s.inventory.offhand = Some(give("shield"));
        let what = format!("{tool} on {block:?}, covered={covered}, sneaking={sneaking}");
        let swing = s.use_swing_hand(0, &w, sneaking);
        assert_eq!(w.get_block(target), Some(block), "prediction must not edit the world");
        let ctx = UseContext { sneaking, others: &[], spare_block: false };
        let used = s.use_held(0, &mut w, &mut entities, &ctx).ok().flatten();
        assert_eq!(used.is_some_and(|u| !u.off_hand), acts, "host: {what}");
        assert_eq!(swing, acts.then_some(Hand::Main), "guest: {what}");
    }
}

#[test]
fn a_missed_item_use_does_not_hide_an_offhand_meal() {
    let mut w = world();
    let mut entities = Entities::new(7);
    let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
    for item in [
        "iron_hoe",
        "brush",
        "flint_and_steel",
        "fire_charge",
        "bone_meal",
        "bucket",
        "glass_bottle",
        "water_bucket",
        "firework_rocket",
        "pig_spawn_egg",
        "item_frame",
        "minecart",
        "end_crystal",
    ] {
        let mut s = session();
        s.inventory.slots[0] = Some(give(item));
        assert_eq!(s.use_swing_hand(0, &w, false), None, "{item} in air");
        assert!(s.use_held(0, &mut w, &mut entities, &ctx).ok().flatten().is_none(), "host used {item}");
        s.inventory.offhand = Some(give("golden_apple"));
        assert_eq!(s.predict_use(0, &w, false, None), PredictedUse::Eat { hand: Hand::Off, drink: false }, "{item}");
    }
    let target = P + IVec3::new(2, 1, 0);
    for item in ["bucket", "glass_bottle"] {
        let mut s = session();
        s.inventory.slots[0] = Some(give(item));
        s.inventory.offhand = Some(give("golden_apple"));
        w.set_block(target, Block::STONE);
        assert!(s.held_up_by_use(0, &w, false));
        w.set_block(target, Block::WATER);
        assert_eq!(s.use_swing_hand(0, &w, false), Some(Hand::Main), "{item} at a source");
        assert!(s.use_held(0, &mut w, &mut entities, &ctx).unwrap().is_some_and(|u| !u.off_hand));
    }
}

#[test]
fn a_failed_stone_placement_leaves_the_other_hand_free() {
    let mut w = world();
    let mut s = session();
    s.inventory.slots[0] = Some(give("stone"));
    s.inventory.offhand = Some(give("golden_apple"));
    for (distance, acts) in [(1, false), (2, true)] {
        let target = P + IVec3::new(distance, 1, 0);
        w.set_block(target, Block::DIRT);
        assert_eq!(s.use_swing_hand(0, &w, false), acts.then_some(Hand::Main));
        assert_eq!(s.held_up_by_use(0, &w, false), !acts);
        assert_eq!(s.place_held(0, &mut w, &[]).is_ok(), acts);
        w.set_block(target, Block::AIR);
    }
}

#[test]
fn a_guest_checks_the_tool_hand_face_permissions_and_cooldown() {
    let mut w = world();
    let mut s = session();
    let hoe = give("iron_hoe");
    s.inventory.slots[0] = Some(hoe);
    assert_eq!(s.use_swing_hand(0, &w, false), None, "no target");
    let target = P + IVec3::new(2, 1, 0);
    w.set_block(target, Block::DIRT);
    s.inventory.offhand = Some(give("shield"));
    s.vitals.cooldowns.start(&hoe, 20);
    assert!(s.held_up_by_use(0, &w, false));
    s.vitals.cooldowns.tick(1.);
    s.set_mode(GameMode::Adventure);
    assert!(s.held_up_by_use(0, &w, false));
    s.set_mode(GameMode::Survival);
    s.inventory.offhand = Some(hoe);
    s.inventory.slots[0] = Some(give("stick"));
    assert_eq!(s.use_swing_hand(0, &w, false), Some(Hand::Off));
    w.set_block(P + IVec3::Y * 3, Block::DIRT);
    s.player.pitch = std::f32::consts::FRAC_PI_2 - 0.01;
    assert_eq!(s.block_target_with(&w, 0).unwrap().1, IVec3::NEG_Y);
    assert_eq!(s.use_swing_hand(0, &w, false), None, "the bottom face cannot be tilled");
}

fn give(text: &str) -> Stack {
    crate::agent::item_argument::parse(text).unwrap_or_else(|e| panic!("{text}: {e}"))
}

#[test]
fn riptide_keeps_the_main_hand_in_rain_but_passes_under_a_roof() {
    use crate::world::{
        terrain::{Dimension, Generation},
        world_type::{WorldKind, WorldOptions},
    };
    use std::time::{Duration, Instant};

    let plains = Arc::new(WorldOptions::new(WorldKind::Flat(Default::default())));
    let generator = Generator::with_options(7, Dimension::Overworld, Generation::LATEST, plains);
    let mut w = World::new_remote(Arc::new(generator), 2);
    for y in Dimension::Overworld.chunk_rows() {
        w.receive_chunk(IVec3::new(0, y, 0), World::flat_test_chunk(y, P.y - 1));
    }
    let until = Instant::now() + Duration::from_secs(10);
    while w.snow_line_at(P.x, P.z).is_none() {
        assert!(Instant::now() < until, "waiting for the plains weather data");
        w.update_background();
        std::thread::yield_now();
    }
    w.raining = true;
    let mut s = session();
    let mut trident = Stack::new(crate::weapons::TRIDENT, 1);
    trident.enchants = trident.enchants.with(enchant::Enchantment::Riptide, 1);
    s.inventory.slots[0] = Some(trident);
    s.inventory.offhand = Some(Stack::new(Item::SPYGLASS, 1));
    assert!(s.in_water_or_rain(&w));
    assert!(!s.start_scoping(0, &w));
    let mut entities = Entities::new(7);
    let charge = |s: &mut PlayerSession, w: &World, entities: &mut Entities| {
        s.start_draw(0, w, entities).unwrap();
        for _ in 0..10 {
            s.tick_draw(0, true, w, entities);
        }
    };
    charge(&mut s, &w, &mut entities);
    let roof = P + 3 * IVec3::Y;
    w.set_block(roof, Block::GLASS);
    assert!(w.sky_exposed(P));
    assert!(s.release_draw(0, &w, &mut entities).is_none(), "sheltered since starting the charge");
    assert!(!s.spinning());
    assert_eq!(s.inventory.get(0).unwrap().damage, 0);
    s.player.in_water = true;
    assert!(s.start_draw(0, &w, &mut entities).is_some(), "water still permits Riptide under glass");
    s.cancel_draw();
    s.player.in_water = false;
    for block in [Block::GLASS, Block::LEAVES, Block::STONE] {
        w.set_block(roof, block);
        assert!(!s.in_water_or_rain(&w), "{block:?}");
        assert!(s.start_draw(0, &w, &mut entities).is_none());
        assert!(s.start_scoping(0, &w));
        assert!(s.using(0).unwrap().off);
        s.stop_scoping();
    }
    w.set_block(roof, Block::AIR);
    charge(&mut s, &w, &mut entities);
    assert!(s.release_draw(0, &w, &mut entities).is_some());
    assert!(s.spinning(), "removing the roof restores Riptide");
}

#[test]
fn each_hand_checks_its_own_cooldown_before_starting_use() {
    let w = world();
    let mut s = session();
    let glass = give(r#"spyglass[use_cooldown={seconds:1,cooldown_group:"test:main"}]"#);
    let other = Stack::new(Item::SPYGLASS, 1);
    s.inventory.slots[0] = Some(glass);
    s.inventory.offhand = Some(other);
    s.vitals.cooldowns.start(&glass, 20);
    assert!(s.start_scoping(0, &w));
    assert!(s.using(0).unwrap().off);
    s.stop_scoping();
    s.vitals.cooldowns.start(&other, 20);
    assert!(!s.start_scoping(0, &w));
    assert!(!s.held_up_by_use(0, &w, false));
    assert_eq!(s.use_swing_hand(0, &w, false), None, "neither cooldown swings an arm");
    s.inventory.offhand = Some(Stack::new(Item::SHIELD, 1));
    assert_eq!(s.shield_hand(0, &w), Some(Hand::Off));
    s.inventory.offhand = Some(Stack::new(Item::MILK_BUCKET, 1));
    assert_eq!(s.consumable_in_hands(0, &w), Some(Item::MILK_BUCKET));
    s.vitals.cooldowns.tick(1.);
    assert_eq!(s.consumable_in_hands(0, &w), None);
    assert!(s.start_scoping(0, &w));
    assert!(!s.using(0).unwrap().off);
}

#[test]
fn a_ready_meal_cannot_take_over_the_hand_already_in_use() {
    let w = world();
    let main = give("golden_apple");
    for item in [Item::SHIELD, Item::SPYGLASS] {
        let mut s = session();
        s.inventory.slots[0] = Some(main);
        s.inventory.offhand = Some(Stack::new(item, 1));
        s.vitals.cooldowns.start(&main, 1);
        let held = PredictedUse::Hold { hand: Hand::Off, animation: UseAnimation::of(item) };
        assert_eq!(s.predict_use(0, &w, false, None), held);
        if item == Item::SHIELD {
            assert!(s.start_blocking(0, &w));
        } else {
            assert!(s.start_scoping(0, &w));
        }
        s.vitals.cooldowns.tick(0.05);
        assert!(!s.item_cooling_down(0));
        assert_eq!(s.predict_use(0, &w, false, None), held);
        assert_eq!(s.using_item(), item == Item::SHIELD);
        assert!(s.using(0).unwrap().off);
        s.tick_blocking(0, false);
        s.tick_scoping(0, false);
        assert_eq!(s.predict_use(0, &w, false, None), PredictedUse::Eat { hand: Hand::Main, drink: false });
    }
}

#[test]
fn a_failed_held_use_neither_swings_nor_hides_an_offhand_action() {
    let mut w = world();
    w.set_block(P + IVec3::new(2, 1, 0), Block::STONE);
    let mut s = session();
    let trident = Stack::new(crate::weapons::TRIDENT, 1);
    let worn = Stack { damage: trident.durability().unwrap() - 1, ..trident };
    let riptide = Stack { enchants: trident.enchants.with(enchant::Enchantment::Riptide, 1), ..trident };
    s.vitals.hunger.food = 20.;
    for unavailable in [give("bread"), give("bread[blocks_attacks={}]"), worn, riptide] {
        for off in [false, true] {
            s.inventory.slots[0] = (!off).then_some(unavailable);
            s.inventory.offhand = off.then_some(unavailable);
            assert!(!s.held_up_by_use(0, &w, false), "{unavailable:?}, off={off}");
            assert_eq!(s.use_swing_hand(0, &w, false), None, "{unavailable:?}, off={off}");
        }
        s.inventory.slots[0] = Some(unavailable);
        for other in ["stone", "bundle", "ender_pearl", "snowball"] {
            s.inventory.offhand = Some(give(other));
            assert!(!s.held_up_by_use(0, &w, false), "{unavailable:?}, {other}");
            assert_eq!(s.use_swing_hand(0, &w, false), Some(Hand::Off), "{unavailable:?}, {other}");
        }
        s.inventory.offhand = Some(give("shield"));
        assert_eq!(s.shield_hand(0, &w), Some(Hand::Off));
        assert!(s.held_up_by_use(0, &w, false));
        assert_eq!(s.use_swing_hand(0, &w, false), None);
    }
    s.inventory.slots[0] = Some(give("stick"));
    s.inventory.offhand = Some(riptide);
    s.player.in_water = true;
    assert!(s.held_up_by_use(0, &w, false));
    s.vitals.cooldowns.start(&riptide, 20);
    assert!(!s.held_up_by_use(0, &w, false));
    assert_eq!(s.use_swing_hand(0, &w, false), None);
}

#[test]
fn a_passengers_noninteractive_stack_passes_to_an_offhand_meal() {
    let mut w = world();
    let mut s = session();
    s.player.vehicle = Some(1);
    s.vitals.hunger.food = 8.;
    s.inventory.offhand = Some(give("bread"));
    for main in ["stick", "iron_ingot", "mace", "bread[!consumable]", "stone"] {
        s.inventory.slots[0] = Some(give(main));
        assert!(s.held_up_by_use(0, &w, false), "{main}");
        assert_eq!(s.use_swing_hand(0, &w, false), None, "{main}");
    }
    for main in ["bundle", "ender_pearl", "snowball", "wind_charge", "iron_helmet", "writable_book"] {
        s.inventory.slots[0] = Some(give(main));
        assert_eq!(s.use_swing_hand(0, &w, false), Some(Hand::Main), "{main}");
    }
    s.vitals.pearl_cooldown = 1.;
    s.vitals.wind_charge_cooldown = 1.;
    s.vitals.chorus_cooldown = 1.;
    s.vitals.horn_cooldown = 1.;
    s.hands.cooldown = 20;
    for main in [
        Item::ENDER_PEARL,
        crate::world::trial::WIND_CHARGE,
        crate::content::chorus::CHORUS_FRUIT,
        Item::GOAT_HORN,
        Item::SHIELD,
    ] {
        s.inventory.slots[0] = Some(Stack::new(main, 1));
        assert_eq!(s.consumable_in_hands(0, &w), Some(Item::BREAD), "{main:?}");
        assert!(s.held_up_by_use(0, &w, false), "{main:?}");
        assert_eq!(s.use_swing_hand(0, &w, false), None, "{main:?}");
    }
    w.set_block(P + IVec3::new(2, 1, 0), Block::CHEST);
    assert_eq!(s.use_swing_hand(0, &w, false), Some(Hand::Main), "a passenger can still open a chest");
    assert!(s.held_up_by_use(0, &w, true), "sneaking skips the chest");
    s.player.hands_busy = true;
    assert_eq!(s.use_swing_hand(0, &w, false), None, "steering prevents the click");
    s.inventory.slots[0] = Some(give("bundle"));
    assert_eq!(s.bundle_hand(0, &w), None);
}

/// `Item.getUseAnimation`: a stack's `consumable` says how it is held up,
/// then `blocks_attacks`, whatever the item is; only a bow, a trident and
/// the others whose class answers for itself don't ask. Nothing swings for
/// one that is held up, not even an animation of `none`.
#[test]
fn a_stacks_own_components_say_how_it_is_used() {
    use UseAnimation as Use;
    let w = world();
    for (text, animation) in [
        ("stick[consumable={}]", Use::Eat),
        ("stick[consumable={animation:\"spear\"}]", Use::Spear),
        ("stick[consumable={animation:\"toot_horn\",consume_seconds:5}]", Use::TootHorn),
        ("stick[consumable={animation:\"none\"}]", Use::None),
        ("bread[consumable={animation:\"bow\"}]", Use::Bow),
        ("honey_bottle[consumable={animation:\"block\"}]", Use::Block),
        ("shield[consumable={animation:\"drink\"}]", Use::Drink),
        ("stick[consumable={animation:\"brush\"},blocks_attacks={}]", Use::Brush),
        ("bread", Use::Eat),
        ("honey_bottle", Use::Drink),
    ] {
        for off in [false, true] {
            let mut s = session();
            s.vitals.hunger.food = 8.0;
            *(if off { &mut s.inventory.offhand } else { &mut s.inventory.slots[0] }) = Some(give(text));
            assert!(s.held_up_by_use(0, &w, false), "{text}");
            s.tick_consumption_either(0, true, &w, &mut Entities::new(1)).unwrap();
            let using = s.using(0).unwrap();
            assert_eq!((using.animation, using.off), (animation, off), "{text}");
        }
    }
    for text in ["shield", "stick[blocks_attacks={}]", "bread[!consumable,blocks_attacks={}]"] {
        let mut s = session();
        s.inventory.slots[0] = Some(give(text));
        assert!(s.held_up_by_use(0, &w, false), "{text}");
        assert!(s.start_blocking(0, &w), "{text}");
        assert_eq!(s.using(0).map(|u| u.animation), Some(Use::Block), "{text}");
    }
    // What was taken off holds nothing up, and a hat that would block is
    // put on first (`Item.use`).
    for text in ["stick", "bread[!consumable]", "shield[!blocks_attacks]", "iron_helmet[blocks_attacks={}]"] {
        let mut s = session();
        s.inventory.slots[0] = Some(give(text));
        assert!(!s.held_up_by_use(0, &w, false), "{text}");
    }
}
