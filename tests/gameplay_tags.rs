//! DEF-05. Drive the same actions with the host's packs, with the tag
//! packet on a guest and again after both have gone back to vanilla.
mod common;

use std::sync::Arc;

use glam::{DVec3, IVec2, IVec3};
use serde_json::json;
use voxelcraft::{
    datapack::active,
    entity::{Ctx, Entities, MobKind as K, PlayerId, Target},
    inventory::{Inventory, Stack},
    item::{Item, Tier, ToolKind},
    lan::{PACK_PART_BYTES, Packet},
    rules::GameMode,
    session::{
        PlayerSession,
        interact::{UseContext, Used},
    },
    simulation::lighting::SpawnLight,
    world::{
        World,
        block::Block,
        terrain::{Dimension, Generator},
    },
};

fn with_tags(name: &str, tags: &[(&str, &[&str])], check: impl Fn(bool)) {
    let _held = common::lock();
    let dir = common::world_dir("gameplay-tags", name);
    let files: Vec<_> = tags
        .iter()
        .map(|(path, ids)| {
            let file = format!("data/minecraft/tags/{path}.json");
            let values: Vec<_> = ids
                .iter()
                .map(|id| match id.strip_prefix('#') {
                    Some(tag) => format!("#minecraft:{tag}"),
                    None => format!("minecraft:{id}"),
                })
                .collect();
            (file, json!({ "replace": true, "values": values }).to_string())
        })
        .collect();
    common::pack(&dir, name, &files.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect::<Vec<_>>());

    let mut host = common::install(&dir);
    check(true);
    let payload = active::lan_tags_payload();
    for (path, _) in tags {
        let (kind, tag) = path.split_once('/').unwrap();
        assert!(payload[kind][tag].is_array(), "missing host tag {path}");
    }
    host.reload_with(&["vanilla"]).unwrap();
    assert_eq!(active::lan_tags_payload(), json!({}));
    check(false);

    let bytes = serde_json::to_vec(&payload).unwrap();
    let mut parts = bytes.chunks(PACK_PART_BYTES).peekable();
    let mut received = Vec::new();
    while let Some(part) = parts.next() {
        let wire = Packet::PackTags { last: parts.peek().is_none(), bytes: part.to_vec() }.encode().unwrap();
        let Ok(Packet::PackTags { last, bytes }) = Packet::decode(&wire[4..]) else { panic!("tag packet") };
        assert_eq!(last, parts.peek().is_none());
        received.extend(bytes);
    }
    let mut guest = active::Remote::default();
    guest.set_tags(&serde_json::from_slice(&received).unwrap());
    guest.install();
    check(true);
    guest.set_tags(&json!({}));
    guest.install();
    check(false);
    std::fs::remove_dir_all(dir).unwrap();
}

fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(42)), Default::default(), 2);
    w.load_test_column(IVec2::ZERO, 0);
    w
}

fn ctx() -> Ctx {
    Ctx {
        players: vec![Target::new(PlayerId::HOST, DVec3::new(6.5, 1., 6.5), true)],
        spawn_light: SpawnLight::DAY,
        daylight: 1.,
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    }
}

const USE: UseContext<'static> = UseContext { sneaking: false, others: &[], spare_block: false };

#[test]
fn rockets_respect_the_deflects_projectiles_tag_for_living_targets_vehicles_and_crystals() {
    use voxelcraft::entity::{EntityEvent, MobSound, breeze, minecart::CartKind};
    with_tags(
        "rocket-deflection",
        &[("entity_type/deflects_projectiles", &["cow", "player", "oak_boat", "end_crystal"])],
        |pack| {
            let w = world();
            let stack = Stack::new(voxelcraft::content::fireworks::FIREWORK_ROCKET, 1);
            for kind in ["breeze", "cow", "player", "oak_boat", "minecart", "end_crystal"] {
                let mut e = Entities::new(7);
                let mut c = ctx();
                let at = c.players[0].pos;
                if kind != "player" {
                    c.players.clear();
                }
                match kind {
                    "player" => {}
                    "oak_boat" => {
                        e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, at);
                    }
                    "minecart" => {
                        e.spawn_cart(CartKind::Rideable, at);
                    }
                    "end_crystal" => {
                        e.crystals.spawn(at, None, false, false);
                    }
                    _ => e.spawn(K::from_name(kind).unwrap(), at),
                }
                let from = at + DVec3::new(-2., 0.25, 0.);
                e.launch_firework(&stack, from, None);
                e.fireworks[0].shot_at_angle = true;
                e.fireworks[0].vel = DVec3::X * 4.;
                let events = e.update(0.05, &w, &c);
                let deflects = match kind {
                    "breeze" => !pack,
                    "minecart" => false,
                    _ => pack,
                };
                assert_eq!(!e.fireworks.is_empty(), deflects, "{kind}, pack={pack}");
                if deflects {
                    assert_eq!(e.fireworks[0].vel, DVec3::NEG_X * 2., "{kind}");
                }
                assert_eq!(
                    events.iter().any(|ev| matches!(
                        ev,
                        EntityEvent::Sound { sound: MobSound::Breeze(breeze::Cue::Deflect), .. }
                    )),
                    kind == "breeze" && !pack
                );
            }
        },
    );
}

fn holding(item: Item, count: u8) -> PlayerSession {
    let mut actor = PlayerSession::new(PlayerId(7), DVec3::new(0.5, 10., 1.));
    actor.set_mode(GameMode::Survival);
    actor.inventory.slots[0] = Some(Stack::new(item, count));
    actor
}

#[test]
fn mount_food_gates_healing_and_love_but_does_not_create_nutrition() {
    with_tags(
        "mounts",
        &[
            ("item/horse_food", &["red_mushroom", "stick"]),
            ("item/llama_food", &["stick"]),
            ("item/zombie_horse_food", &["apple"]),
            ("item/camel_food", &["stick"]),
            ("item/camel_husk_food", &["stick"]),
        ],
        |pack| {
            let mushroom = Item::from_block(Block::RED_MUSHROOM);
            let hay = Item::from_block(Block::HAY_BALE);
            let cactus = Item::from_block(Block::CACTUS);
            for (kind, item, heal) in [
                (K::Horse, Item::WHEAT, if pack { 0. } else { 2. }),
                (K::Horse, Item::STICK, 0.),
                (K::Donkey, mushroom, if pack { 3. } else { 0. }),
                (K::Mule, mushroom, if pack { 3. } else { 0. }),
                (K::Llama, hay, if pack { 0. } else { 10. }),
                (K::Llama, Item::STICK, 0.),
                (K::ZombieHorse, mushroom, if pack { 0. } else { 3. }),
                (K::ZombieHorse, Item::APPLE, if pack { 3. } else { 0. }),
                (K::Camel, cactus, if pack { 0. } else { 2. }),
                (K::Camel, Item::STICK, if pack { 2. } else { 0. }),
                (K::CamelHusk, Item::RABBIT_FOOT, if pack { 0. } else { 2. }),
                (K::CamelHusk, Item::STICK, if pack { 2. } else { 0. }),
            ] {
                let mut e = Entities::new(7);
                e.spawn(kind, DVec3::new(2., 0., 0.));
                e.mobs[0].health = 1.;
                let mut inv = Inventory::default();
                inv.slots[0] = Some(Stack::new(item, 2));
                e.use_mount(DVec3::Y * 0.5, DVec3::X, 4., PlayerId::HOST, &mut inv, 0, false);
                assert_eq!(e.mobs[0].health, 1. + heal, "{kind:?} {item:?} pack {pack}");
                assert_eq!(inv.get(0).unwrap().count, if heal > 0. { 1 } else { 2 });
            }
            assert_eq!(K::Horse.breeding_food(Item::GOLDEN_CARROT), !pack);
            assert_eq!(K::Llama.breeding_food(hay), !pack);
            assert!(!K::Horse.breeding_food(mushroom));
        },
    );
}

#[test]
fn a_taming_attempt_a_meal_and_the_bucket_left_behind_are_separate() {
    use voxelcraft::entity::nautilus::Use;
    with_tags(
        "nautilus",
        &[
            ("item/nautilus_taming_items", &["diamond"]),
            ("item/nautilus_bucket_food", &["stick"]),
            ("item/nautilus_food", &["stick", "cod_bucket"]),
        ],
        |pack| {
            let feed = |item, tame| {
                let mut e = Entities::new(8);
                e.spawn(K::Nautilus, DVec3::ZERO);
                e.mobs[0].mount.as_mut().unwrap().tame = tame;
                e.mobs[0].health = 1.;
                let result = e.use_nautilus(0, Some(Stack::new(item, 1)), PlayerId::HOST);
                assert_eq!(e.mobs[0].health, if matches!(result, Some(Use::Ate { .. })) { 3. } else { 1. });
                result
            };
            assert_eq!(matches!(feed(Item::DIAMOND, false), Some(Use::Tamed { bucket: false, .. })), pack);
            assert_eq!(matches!(feed(Item::PUFFERFISH_BUCKET, false), Some(Use::Tamed { bucket: true, .. })), !pack);
            assert_eq!(feed(Item::COD_BUCKET, true), Some(Use::Ate { bucket: !pack }));
            assert_eq!(feed(Item::STICK, true), pack.then_some(Use::Ate { bucket: true }));
            assert_eq!(feed(Item::SALMON, true), (!pack).then_some(Use::Ate { bucket: false }));
        },
    );
}

#[test]
fn tadpoles_and_dolphins_grow_and_tempted_sniffers_stop_digging() {
    use voxelcraft::entity::sniffer;
    with_tags(
        "growth",
        &[("item/frog_food", &["stick"]), ("item/fishes", &["stick"]), ("item/sniffer_food", &["stick"])],
        |pack| {
            let mut w = world();
            for (item, fed) in [(Item::STICK, pack), (Item::SLIME_BALL, !pack)] {
                let mut e = Entities::new(12);
                e.spawn(K::Tadpole, DVec3::ZERO);
                assert_eq!(e.feed_tadpole(0, item, &w), fed);
                assert_eq!(e.mobs[0].frog.as_ref().unwrap().age > 0, fed);
            }
            for (item, fed) in [(Item::STICK, pack), (Item::COD, !pack)] {
                let mut e = Entities::new(12);
                e.spawn(K::Dolphin, DVec3::new(2., 11.5, 1.));
                e.mobs[0].baby = true;
                e.mobs[0].age = -24000;
                let mut actor = holding(item, 2);
                actor.use_held(0, &mut w, &mut e, &USE).unwrap();
                assert_eq!(e.mobs[0].age > -24000, fed, "dolphin");
                assert_eq!(actor.inventory.get(0).unwrap().count, if fed { 1 } else { 2 });
            }
            for (item, tempted) in [(Item::STICK, pack), (Item::TORCHFLOWER_SEEDS, !pack)] {
                let mut e = Entities::new(12);
                e.spawn(K::Sniffer, DVec3::new(4.5, 1., 4.5));
                e.mobs[0].on_ground = true;
                e.mobs[0].sniffer.as_mut().unwrap().digging = true;
                let mut c = ctx();
                c.players[0].offhand_item = Some(item);
                e.tick_sniffers(0.05, &mut w, &c);
                assert_eq!(e.mobs[0].sniffer.as_ref().unwrap().pose == sniffer::DIGGING, !tempted);
            }
        },
    );
}

#[test]
fn a_ghastling_eats_what_a_harnessed_adult_follows() {
    use voxelcraft::entity::happy_ghast::{Use, tempted_by};
    with_tags(
        "ghast",
        &[("item/happy_ghast_food", &["stick"]), ("item/happy_ghast_tempt_items", &["snowball", "diamond"])],
        |pack| {
            let mut e = Entities::new(1);
            e.spawn(K::HappyGhast, DVec3::ZERO);
            assert!(tempted_by(&e.mobs[0], Item::SNOWBALL));
            assert!(!tempted_by(&e.mobs[0], Item::STICK));
            assert_eq!(tempted_by(&e.mobs[0], Item::DIAMOND), pack);
            e.mobs[0].baby = true;
            e.mobs[0].age = -24000;
            for (item, fed) in [(Item::STICK, pack), (Item::SNOWBALL, !pack)] {
                assert_eq!(tempted_by(&e.mobs[0], item), fed);
                assert_eq!(e.use_happy_ghast(0, Some(Stack::new(item, 1))), fed.then_some(Use::Fed));
            }
            assert_eq!(e.mobs[0].age, -21600);
        },
    );
}

#[test]
fn dancing_allays_duplicate_and_golems_scrape_or_revive_with_the_tagged_tool() {
    use voxelcraft::world::{copper::Stage, copper_golem_statue as statue};
    with_tags(
        "interactions",
        &[("item/duplicates_allays", &["stick"]), ("item/axes", &["iron_pickaxe", "shears"])],
        |pack| {
            let mut w = world();
            for (item, duplicates) in [(Item::STICK, pack), (Item::AMETHYST_SHARD, !pack)] {
                let mut actor = holding(item, 2);
                let mut e = Entities::new(1);
                e.spawn(K::Allay, DVec3::new(2., 11.4, 1.));
                let state = e.mobs[0].allay.as_mut().unwrap();
                state.set_jukebox_playing(IVec3::new(1, 10, 1), true);
                state.liked = Some(Stack::new(Item::DIAMOND, 1));
                let used = actor.use_held(0, &mut w, &mut e, &USE).unwrap();
                assert_eq!(used.is_some(), duplicates);
                assert_eq!(e.mobs.len(), if duplicates { 2 } else { 1 });
                assert_eq!(actor.inventory.get(0).unwrap().count, if duplicates { 1 } else { 2 });
                if duplicates {
                    assert!(!e.duplicate_allay(0), "duplication cooldown");
                }
            }
            let p = IVec3::new(2, 11, 1);
            for (kind, scrapes) in [(ToolKind::Axe, !pack), (ToolKind::Pickaxe, pack)] {
                let item = Item::tool(kind, Tier::Iron);
                let mut actor = holding(item, 1);
                actor.player.pos.z = 1.5;
                let mut e = Entities::new(1);
                e.spawn_copper_golem(p.as_dvec3() + DVec3::new(0.5, 0., 0.5), Stage::Weathered, false);
                let used = actor.use_held(0, &mut w, &mut e, &USE).unwrap();
                assert_eq!(matches!(used.map(|u| u.used), Some(Used::Scraped { .. })), scrapes);
                assert_eq!(
                    e.mobs[0].copper_golem.as_ref().unwrap().stage,
                    if scrapes { Stage::Exposed } else { Stage::Weathered }
                );
                assert_eq!(actor.inventory.get(0).unwrap().damage, u16::from(scrapes));

                let mut e = Entities::new(2);
                let s = statue::Statue::new(Stage::Unaffected, false);
                assert!(w.set_block(p, statue::block(s)));
                actor.use_held(0, &mut w, &mut e, &USE).unwrap().unwrap();
                assert_eq!(e.count(K::CopperGolem), usize::from(scrapes));
                assert_eq!(w.get_block(p), Some(if scrapes { Block::AIR } else { statue::block(s.cycle_pose()) }));
                assert_eq!(actor.inventory.get(0).unwrap().damage, 2 * u16::from(scrapes));
                w.set_block(p, Block::AIR);
            }
        },
    );
}

#[test]
fn spears_gate_real_pickup_even_when_the_main_hand_is_empty() {
    with_tags(
        "spears",
        &[("item/spears", &["stick"]), ("item/wither_skeleton_disliked_weapons", &["iron_sword"])],
        |pack| {
            let w = world();
            let c = ctx();
            for kind in [K::Skeleton, K::Stray, K::Bogged, K::Parched, K::WitherSkeleton, K::Drowned, K::Zombie] {
                for (item, refused) in [
                    (Item::STICK, pack),
                    (voxelcraft::weapons::spear(Tier::Iron), !pack),
                    (Item::tool(ToolKind::Sword, Tier::Iron), pack && kind == K::WitherSkeleton),
                    (Item::BOW, !pack && kind == K::WitherSkeleton),
                    (Item::CROSSBOW, !pack && kind == K::WitherSkeleton),
                ] {
                    let mut e = Entities::new(1);
                    let p = IVec3::new(4, 1, 4);
                    e.spawn(kind, p.as_dvec3() + DVec3::new(0.5, 0., 0.5));
                    e.mobs[0].equipment = Default::default();
                    e.mobs[0].can_pick_up_loot = true;
                    e.drop_from_block(Stack::new(item, 1), p);
                    e.items[0].pickup_delay = 0.;
                    e.update(0.05, &w, &c);
                    let taken = kind == K::Zombie || !refused;
                    assert_eq!(e.items.is_empty(), taken, "{kind:?} {item:?} pack {pack}");
                    assert_eq!(e.mobs[0].equipment.main_hand().map(|s| s.item), taken.then_some(item));
                }
            }
        },
    );
}

#[test]
fn preferred_weapons_change_actual_piglin_and_skeleton_pickup() {
    use voxelcraft::entity::equipment::Slot;
    with_tags(
        "weapons",
        &[("item/piglin_preferred_weapons", &["stick"]), ("item/skeleton_preferred_weapons", &["stick"])],
        |pack| {
            let w = world();
            let mut c = ctx();
            c.players.clear();
            let gold = Item::tool(ToolKind::Sword, Tier::Gold);
            let iron = Item::tool(ToolKind::Sword, Tier::Iron);
            assert_eq!(voxelcraft::entity::mob_combat::prefers(K::Piglin, Item::CHARGED_CROSSBOW), Some(!pack));
            for (kind, baby, held, dropped, replace) in [
                (K::Piglin, false, gold, Item::STICK, pack),
                (K::Piglin, false, gold, Item::CROSSBOW, !pack),
                (K::Piglin, false, gold, iron, false),
                (K::Piglin, false, Item::CROSSBOW, iron, pack),
                (K::Piglin, true, gold, Item::STICK, false),
                (K::PiglinBrute, false, gold, Item::STICK, false),
                (K::Parched, false, iron, Item::BOW, !pack),
                (K::Parched, false, Item::BOW, Item::STICK, pack),
                (K::Parched, false, Item::BOW, iron, pack),
                (K::WitherSkeleton, false, iron, Item::STICK, false),
            ] {
                // Piglins fetch items through their brain. CanPickUpLoot
                // also enables the shared equipment pass before that pickup.
                let flags: &[bool] = if kind == K::Piglin { &[false, true] } else { &[true] };
                for &can_pick_up in flags {
                    let mut e = Entities::new(1);
                    let p = IVec3::new(4, 1, 4);
                    e.spawn(kind, p.as_dvec3() + DVec3::new(0.5, 0., 0.5));
                    let m = &mut e.mobs[0];
                    m.baby = baby;
                    m.can_pick_up_loot = can_pick_up;
                    m.equipment.set(Slot::MainHand, Some(Stack::new(held, 1)));
                    m.equipment.set_drop_chance(Slot::MainHand, 0.);
                    // PiglinAi takes one weapon even from a stack.
                    let count = if kind == K::Piglin && dropped == Item::STICK { 2 } else { 1 };
                    e.drop_from_block(Stack::new(dropped, count), p);
                    e.items[0].pickup_delay = 0.;
                    e.update(0.05, &w, &c);
                    let actual = e.mobs[0].main_hand().unwrap().item;
                    assert_eq!(
                        actual,
                        if replace { dropped } else { held },
                        "{kind:?} baby {baby} CanPickUpLoot {can_pick_up} {held:?} -> {dropped:?} pack {pack}"
                    );
                    assert_eq!(e.mobs[0].main_hand().unwrap().count, 1);
                    assert_eq!(e.items.first().map_or(0, |i| i.stack.count), count - u8::from(replace));
                    assert_eq!(e.mobs[0].equipment.is_preserved(Slot::MainHand), replace);
                    if replace {
                        let mut loaded = Entities::new(2);
                        loaded.load_nether_mobs(&e.nether_mobs_to_string());
                        assert_eq!(loaded.mobs[0].main_hand(), e.mobs[0].main_hand());
                        assert!(loaded.mobs[0].equipment.is_preserved(Slot::MainHand));
                    }
                }
            }
        },
    );
}

#[test]
fn a_note_blocks_top_passes_the_tagged_item_and_the_side_still_tunes() {
    use voxelcraft::world::{gadgets, skulls};
    with_tags("note", &[("item/noteblock_top_instruments", &["snowball", "torch"])], |pack| {
        let mut w = world();
        let mut e = Entities::new(9);
        let p = IVec3::new(3, 9, 3);
        assert!(w.set_block(p, gadgets::note(5, false)));
        let mut actor = holding(Item::SNOWBALL, 2);
        actor.player.pos = DVec3::new(3.5, 10., 3.5);
        actor.player.pitch = -std::f32::consts::FRAC_PI_2;
        let used = actor.use_held(0, &mut w, &mut e, &USE).unwrap().unwrap().used;
        assert_eq!(matches!(used, Used::ProjectileThrown { .. }), pack);
        assert_eq!(w.get_block(p).and_then(gadgets::pitch), Some(if pack { 5 } else { 6 }));
        actor.inventory.slots[0] = Some(Stack::new(skulls::item(skulls::Kind::Creeper), 1));
        assert_eq!(actor.block_takes_use(0, &w, false), pack, "a removed head loses priority");
        actor.inventory.slots[0] = Some(Stack::new(Block::TORCH, 1));
        actor.use_held(0, &mut w, &mut e, &USE).unwrap().unwrap();
        assert_eq!(w.get_block(p + IVec3::Y), Some(if pack { Block::TORCH } else { Block::AIR }));
        w.set_block(p + IVec3::Y, Block::AIR);
        actor.inventory.slots[0] = Some(Stack::new(Item::SNOWBALL, 1));
        actor.player.pos = DVec3::new(1., 8., 3.5);
        actor.player.pitch = 0.;
        let used = actor.use_held(0, &mut w, &mut e, &USE).unwrap().unwrap().used;
        assert!(matches!(used, Used::Redstone { .. }));
    });
}

#[test]
fn loom_slots_still_require_the_dye_and_pattern_components() {
    use voxelcraft::{
        agent::{Agent, Command},
        color::DyeColor,
        content::banner_patterns as bp,
    };
    with_tags(
        "loom",
        &[("item/loom_dyes", &["blue_dye", "stick"]), ("item/loom_patterns", &["creeper_banner_pattern", "stick"])],
        |pack| {
            let banner = Stack::new(bp::banner_item(DyeColor::White), 1);
            let flower = bp::every_item().next().unwrap();
            let creeper = bp::every_item().nth(1).unwrap();
            assert!(bp::provides(flower).is_some());
            assert_eq!(bp::loom_slot_for(flower), (!pack).then_some(2));
            assert_eq!(bp::selectable(Some(Stack::new(flower, 1))).is_empty(), pack);
            assert_eq!(bp::loom_slot_for(creeper), Some(2));
            let pattern = bp::selectable(Some(Stack::new(creeper, 1)))[0];
            for (item, allowed) in [(DyeColor::Red.dye(), !pack), (DyeColor::Blue.dye(), true), (Item::STICK, false)] {
                assert_eq!(bp::loom_slot_for(item), allowed.then_some(1));
                assert_eq!(bp::loom_result(banner, Stack::new(item, 1), pattern).is_some(), allowed);
            }
            assert!(bp::selectable(Some(Stack::new(Item::STICK, 1))).is_empty());
            let mut w = world();
            w.set_block(IVec3::new(7, 2, 4), Block::LOOM);
            for (provider, dye, allowed) in
                [(flower, DyeColor::Blue, !pack), (creeper, DyeColor::Red, !pack), (creeper, DyeColor::Blue, true)]
            {
                let mut agent = Agent::new(DVec3::new(4.5, 1., 4.5));
                let slots = &mut agent.session.inventory.slots;
                slots[0] = Some(banner);
                slots[1] = Some(Stack::new(dye.dye(), 1));
                slots[2] = Some(Stack::new(provider, 1));
                let pattern = bp::provides(provider).unwrap();
                let cmd = Command::Loom(pattern.name().into(), dye);
                let result = agent.execute(cmd, &mut w, &mut Entities::new(1), &[]);
                assert_eq!(result.is_ok(), allowed, "{result:?}");
                let inv = &agent.session.inventory;
                let woven = inv.get(inv.find(banner.item).unwrap()).unwrap();
                assert_eq!(bp::patterns(&woven).layers.len(), usize::from(allowed));
                assert_eq!(inv.find(dye.dye()).is_none(), allowed);
                assert!(inv.find(provider).is_some());
            }
        },
    );
}

#[test]
fn swallowing_recomputes_each_of_the_thirteen_builtin_archetypes() {
    use voxelcraft::entity::sulfur_cube::{Archetype as A, Use, resolve};
    with_tags(
        "archetypes",
        &[
            ("item/sulfur_cube_archetype/bouncy", &["coal", "book"]),
            ("item/sulfur_cube_archetype/cold", &["diamond"]),
            ("item/sulfur_cube_archetype/explosive", &["emerald", "book"]),
            ("item/sulfur_cube_archetype/fast_flat", &["flint"]),
            ("item/sulfur_cube_archetype/fast_sliding", &["string"]),
            ("item/sulfur_cube_archetype/high_resistance", &["stick"]),
            ("item/sulfur_cube_archetype/hot", &["redstone", "book"]),
            ("item/sulfur_cube_archetype/light", &["charcoal"]),
            ("item/sulfur_cube_archetype/regular", &["wheat"]),
            ("item/sulfur_cube_archetype/slow_bouncy", &["apple"]),
            ("item/sulfur_cube_archetype/slow_flat", &["carrot"]),
            ("item/sulfur_cube_archetype/slow_sliding", &["potato"]),
            ("item/sulfur_cube_archetype/sticky", &["sugar"]),
        ],
        |pack| {
            for (a, added) in [
                (A::Bouncy, Item::COAL),
                (A::Cold, Item::DIAMOND),
                (A::Explosive, Item::EMERALD),
                (A::FastFlat, Item::FLINT),
                (A::FastSliding, Item::STRING),
                (A::HighResistance, Item::STICK),
                (A::Hot, Item::REDSTONE),
                (A::Light, Item::CHARCOAL),
                (A::Regular, Item::WHEAT),
                (A::SlowBouncy, Item::APPLE),
                (A::SlowFlat, Item::CARROT),
                (A::SlowSliding, Item::POTATO),
                (A::Sticky, Item::SUGAR),
            ] {
                let original = a.item_names().iter().find_map(|(n, en)| resolve(n, en)).unwrap();
                let (yes, no) = if pack { (added, original) } else { (original, added) };
                let mut e = Entities::new(12);
                e.spawn(K::SulfurCube, DVec3::new(3.5, 1., 3.5));
                assert_eq!(e.use_sulfur_cube(0, Some(Stack::new(no, 1))), None, "{a:?}");
                assert_eq!(e.use_sulfur_cube(0, Some(Stack::new(yes, 2))), Some(Use::Swallowed), "{a:?}");
                assert_eq!(e.mobs[0].sulfur_physics(), Some(a.physics()), "{a:?}");
                assert_eq!(e.mobs[0].sulfur_body().unwrap().count, 1);
                if a == A::Explosive {
                    assert_eq!(
                        e.use_sulfur_cube(0, Some(Stack::new(Item::FIRE_CHARGE, 1))),
                        Some(Use::Lit { charge: true })
                    );
                    let mut restored = Entities::new(13);
                    restored.load_nether_mobs(&e.nether_mobs_to_string());
                    let m = &restored.mobs[0];
                    assert_eq!(m.sulfur_body().unwrap().item, yes);
                    assert_eq!(m.sulfur_physics(), Some(a.physics()));
                    assert_eq!(m.sulfur_cube.as_ref().unwrap().fuse, 120);
                }
                if a == A::Cold {
                    e.mobs[0].on_ground = true;
                    let events = e.update(0.05, &world(), &ctx());
                    assert!(events.iter().any(|ev| matches!(ev, voxelcraft::entity::EntityEvent::FrostWalk { .. })));
                }
            }
            if pack {
                let mut e = Entities::new(12);
                e.spawn(K::SulfurCube, DVec3::ZERO);
                assert_eq!(e.use_sulfur_cube(0, Some(Stack::new(Item::BOOK, 1))), Some(Use::Swallowed));
                let p = e.mobs[0].sulfur_physics().unwrap();
                assert!(p.explosion.is_some() && p.contact_damage.is_some() && p.buoyant);
                assert_eq!((p.knockback_resistance, p.bounciness), (-2., 1.));
                assert!((p.friction - 0.027).abs() < 1.0e-6);
                assert_eq!(p.push_sound, A::Hot.physics().push_sound);
            }
        },
    );
}

#[test]
fn sulfur_cube_growth_and_untyped_swallowable_items() {
    use voxelcraft::entity::sulfur_cube::{BABY_SIZE, Use};
    with_tags(
        "swallow",
        &[("item/sulfur_cube_food", &["stick"]), ("item/sulfur_cube_swallowable", &["iron_pickaxe"])],
        |pack| {
            let mut e = Entities::new(1);
            e.spawn(K::SulfurCube, DVec3::ZERO);
            let tool = Item::tool(ToolKind::Pickaxe, Tier::Iron);
            let stack = Stack { damage: 12, ..Stack::new(tool, 1) };
            assert_eq!(voxelcraft::entity::sulfur_cube::physics_of(Some(&stack)).is_some(), pack);
            assert_eq!(e.use_sulfur_cube(0, Some(stack)), pack.then_some(Use::Swallowed));
            if pack {
                assert_eq!(e.mobs[0].sulfur_body(), Some(&stack));
                let p = e.mobs[0].sulfur_physics().unwrap();
                assert_eq!((p.bounciness, p.knockback_resistance, p.friction, p.air_drag), (0., 0., 1., 1.));
                assert_eq!(e.use_sulfur_cube(0, Some(Stack::new(Item::SHEARS, 1))), Some(Use::Sheared));
                assert_eq!(e.items[0].stack, stack);
            }
            assert_eq!(e.use_sulfur_cube(0, Some(Stack::new(Block::TNT, 1))), (!pack).then_some(Use::Swallowed));
            e.spawn(K::SulfurCube, DVec3::ZERO);
            e.mobs[1].set_sulfur_size(BABY_SIZE);
            for (item, fed) in [(Item::STICK, pack), (Item::SLIME_BALL, !pack)] {
                assert_eq!(e.use_sulfur_cube(1, Some(Stack::new(item, 1))), fed.then_some(Use::Fed));
            }
            assert_eq!(e.mobs[1].age, -21600);
        },
    );
}

#[test]
fn villagers_pick_up_requested_items_and_plant_from_their_saved_inventory() {
    use voxelcraft::{
        entity::{EntityEvent, villager::Profession},
        inventory::stack_from_str,
    };
    with_tags(
        "farmers",
        &[
            ("item/villager_plantable_seeds", &["stick", "pumpkin_seeds"]),
            ("item/villager_picks_up", &["stick", "pumpkin_seeds"]),
        ],
        |pack| {
            let mut w = world();
            let c = ctx();
            let p = IVec3::new(10, 1, 10);
            let pos = p.as_dvec3() + DVec3::new(0.5, 0., 0.5);
            let job = p + IVec3::X * 2;
            let drop_item = |e: &mut Entities, item| {
                e.drop_from_block(Stack::new(item, 2), p);
                e.items.last_mut().unwrap().pickup_delay = 0.;
            };
            let mut e = Entities::new(8);
            e.spawn(K::Villager, pos);
            drop_item(&mut e, Item::STICK);
            drop_item(&mut e, Item::WHEAT_SEEDS);
            drop_item(&mut e, Item::BREAD);
            e.villager_griefing = false;
            e.update(0.05, &w, &c);
            assert_eq!(e.items.len(), 3);
            e.villager_griefing = true;
            e.update(0.05, &w, &c);
            assert_eq!(e.items.len(), 1, "villager food is requested independently");
            assert_eq!(e.items[0].stack.item, if pack { Item::WHEAT_SEEDS } else { Item::STICK });

            // The profession's requests override a removal from #villager_picks_up.
            assert!(w.set_block(job, Block::COMPOSTER));
            let farmer = e.mobs[0].villager.as_mut().unwrap();
            farmer.set_profession(Profession::Farmer);
            farmer.job = Some(job);
            drop_item(&mut e, Item::PUMPKIN_SEEDS);
            e.update(0.05, &w, &c);
            let saved = e.villagers_to_string();
            let mut restored = Entities::new(23);
            restored.load_villagers(&saved);
            let contents = |e: &Entities| {
                let v: serde_json::Value = serde_json::from_str(&e.villagers_to_string()).unwrap();
                v["mobs"][0]["food"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter_map(|s| stack_from_str(s.as_str()?).unwrap())
                    .collect::<Vec<_>>()
            };
            assert!(contents(&restored).contains(&Stack::new(Item::WHEAT_SEEDS, 2)));
            assert_eq!(contents(&restored).contains(&Stack::new(Item::PUMPKIN_SEEDS, 2)), pack);
            for x in -1..=1 {
                for z in -1..=1 {
                    assert!(w.set_block(p + IVec3::new(x, -1, z), Block::FARMLAND));
                }
            }
            let seed = if pack { Item::PUMPKIN_SEEDS } else { Item::WHEAT_SEEDS };
            let planted = (0..500).find_map(|_| {
                restored.update(0.05, &w, &c).into_iter().find_map(|ev| match ev {
                    EntityEvent::VillagerPlant { block, .. } => Some(block),
                    _ => None,
                })
            });
            assert_eq!(planted, seed.places(), "farmer skips a tagged non-block and removed seeds");
            assert!(contents(&restored).contains(&Stack::new(seed, 1)));
        },
    );
}

#[path = "gameplay_tags/blocks.rs"]
mod blocks;

#[path = "gameplay_tags/teleport.rs"]
mod teleport;

#[path = "gameplay_tags/surfaces.rs"]
mod surfaces;

#[test]
fn a_panda_picks_up_the_whole_stack_separately_from_breeding_food() {
    with_tags("panda", &[("item/panda_eats_from_ground", &["stick"])], |pack| {
        let w = world();
        let c = ctx();
        let p = IVec3::new(7, 1, 7);
        let bamboo = Item::from_block(voxelcraft::world::overworld_blocks::BAMBOO);
        for (item, count, eats) in [(bamboo, 16, !pack), (Item::CAKE, 1, !pack), (Item::STICK, 9, pack)] {
            let mut e = Entities::new(15);
            e.spawn(K::Panda, p.as_dvec3() + DVec3::new(0.5, 0., 0.5));
            let stack = Stack::new(item, count);
            e.drop_from_block(stack, p);
            e.items[0].pickup_delay = 0.;
            e.villager_griefing = false;
            e.update(0.05, &w, &c);
            assert_eq!(e.items.len(), 1);
            e.villager_griefing = true;
            e.update(0.05, &w, &c);
            assert_eq!(e.items.is_empty(), eats);
            assert_eq!(e.mobs[0].animal.as_ref().unwrap().mouth, eats.then_some(stack));
            assert_eq!(K::Panda.breeding_food(item), item == bamboo);
        }
    });
}

#[test]
fn collar_tags_are_independent_and_require_both_a_color_and_the_owner() {
    use voxelcraft::color::DyeColor;
    with_tags(
        "collars",
        &[("item/cat_collar_dyes", &["blue_dye", "stick"]), ("item/wolf_collar_dyes", &["yellow_dye", "stick"])],
        |pack| {
            for kind in [K::Cat, K::Wolf] {
                for (item, color) in [
                    (DyeColor::Blue.dye(), (!pack || kind == K::Cat).then_some(DyeColor::Blue)),
                    (DyeColor::Yellow.dye(), (!pack || kind == K::Wolf).then_some(DyeColor::Yellow)),
                    (Item::STICK, None),
                ] {
                    let mut e = Entities::new(2);
                    e.spawn(kind, DVec3::ZERO);
                    let actor = e.mobs[0].animal.as_mut().unwrap();
                    actor.owner = Some(PlayerId::HOST);
                    actor.collar = DyeColor::Red;
                    let held = Some(Stack::new(item, 1));
                    assert_eq!(e.use_animal(0, held, PlayerId(9)), None);
                    assert_eq!(e.use_animal(0, held, PlayerId::HOST), Some(color.is_some()));
                    assert_eq!(e.mobs[0].animal.as_ref().unwrap().collar, color.unwrap_or(DyeColor::Red));
                }
            }
        },
    );
}

#[test]
fn shearing_checks_the_saved_antenna_item_not_what_can_be_equipped() {
    use voxelcraft::world::copper::Stage;
    with_tags("shearing", &[("item/shearable_from_copper_golem", &["stick"])], |pack| {
        let mut w = world();
        for (item, shears) in [(Item::STICK, pack), (Item::from_block(Block::POPPY), !pack)] {
            let mut actor = holding(Item::SHEARS, 1);
            let mut e = Entities::new(2);
            e.spawn_copper_golem(DVec3::new(2.5, 11., 1.), Stage::Weathered, false);
            let golem = e.mobs[0].copper_golem.as_mut().unwrap();
            let stack = Stack::new(item, 1);
            assert_eq!(golem.equip_antenna(stack).is_some(), item != Item::STICK);
            golem.antenna = Some(stack);
            let saved = golem.save();
            golem.antenna = None;
            golem.load(&saved);
            let used = actor.use_held(0, &mut w, &mut e, &USE).unwrap();
            assert_eq!(used.is_some(), shears);
            assert_eq!(e.mobs[0].copper_golem.as_ref().unwrap().antenna.is_none(), shears);
            assert_eq!(e.items.first().map(|i| i.stack), shears.then_some(stack));
            assert_eq!(actor.inventory.get(0).unwrap().damage, u16::from(shears));
        }
    });
}

#[test]
fn a_mount_follows_the_tempting_hand_even_when_its_food_was_replaced() {
    use voxelcraft::world::nether_biome_blocks::WARPED_FUNGUS;
    with_tags(
        "temptation",
        &[
            ("item/llama_food", &["stick"]),
            ("item/llama_tempt_items", &["hay_block", "diamond"]),
            ("item/strider_food", &["stick"]),
            ("item/strider_tempt_items", &["warped_fungus", "diamond"]),
            ("item/horse_tempt_items", &["diamond"]),
            ("item/zombie_horse_food", &["diamond"]),
        ],
        |pack| {
            let w = world();
            let follows = |kind, item| {
                let pos = DVec3::new(5.5, 1., 10.5);
                let mut c = ctx();
                c.players[0].pos = pos + DVec3::X * 6.;
                c.players[0].offhand_item = Some(item);
                let mut e = Entities::new(3);
                e.spawn(kind, pos);
                e.mobs[0].on_ground = true;
                for _ in 0..32 {
                    e.update(0.05, &w, &c);
                }
                e.mobs[0].pos.x - pos.x > 1.
            };
            for (kind, usual, retained) in [
                (K::Llama, Item::from_block(Block::HAY_BALE), true),
                (K::Strider, Item::from_block(WARPED_FUNGUS), true),
                (K::Horse, Item::GOLDEN_CARROT, !pack),
                (K::ZombieHorse, Item::from_block(Block::RED_MUSHROOM), !pack),
            ] {
                assert_eq!(follows(kind, usual), retained, "{kind:?} original item");
                assert_eq!(follows(kind, Item::DIAMOND), pack, "{kind:?} added item");
                assert!(!follows(kind, Item::STICK), "{kind:?} unrelated food");
            }
        },
    );
}
