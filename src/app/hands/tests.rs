use super::*;
use glam::IVec3;
use std::sync::Arc;
use voxelcraft::{
    entity::{PlayerId, minecart::CartKind},
    inventory::Stack,
    player::EYE_HEIGHT,
    world::{chunk::ChunkData, copper::Stage, copper_golem_statue as statue, terrain::Generator},
};

#[test]
fn use_button_tries_the_offhand_when_a_trident_cannot_charge() {
    use voxelcraft::{content::item_use::UseAnimation, enchant::Enchantment, weapons::TRIDENT};

    let mut audio = Audio::new(true, 0., "");
    let trident = Stack::new(TRIDENT, 1);
    let worn = Stack { damage: trident.durability().unwrap() - 1, ..trident };
    let riptide = Stack { enchants: trident.enchants.with(Enchantment::Riptide, 1), ..trident };
    for (main, wet, cooling, passes) in [
        (worn, false, false, true),
        (riptide, false, false, true),
        (riptide, true, false, false),
        (trident, false, true, true),
    ] {
        for off in [Item::SHIELD, Item::SPYGLASS, Item::BREAD] {
            let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
            world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
            let mut session = PlayerSession::new(PlayerId::HOST, DVec3::new(8.5, 144., 8.5));
            session.player.in_water = wet;
            session.vitals.hunger.food = 5.;
            session.inventory.slots[0] = Some(main);
            session.inventory.offhand = Some(Stack::new(off, 1));
            if cooling {
                session.vitals.cooldowns.start(&main, 20);
            }
            let mut actor = Actor {
                session: &mut session,
                body: &mut Body::default(),
                hand: &mut HandAnim::default(),
                world: &mut world,
                entities: &mut Entities::new(7),
                audio: &mut audio,
                gamerules: &GameRules::default(),
                sneaking: false,
                sprinting: false,
                others: &[],
                spear: None,
                requests: Vec::new(),
            };
            actor.use_button(true);
            assert_eq!(actor.hand.swing_time(), None, "{main:?}, {off:?}, cooling={cooling}");
            assert_eq!(actor.hand.off_swing_time(), None);
            actor.act(true, 0.05, false);
            let using = actor.session.using(0).unwrap_or_else(|| panic!("{main:?}, {off:?}, cooling={cooling}"));
            let expected = if passes { UseAnimation::of(off) } else { UseAnimation::Trident };
            assert_eq!((using.off, using.animation), (passes, expected));
            // Becoming wet or dry does not transfer an ongoing use.
            actor.session.player.in_water = !wet;
            actor.act(true, 0.05, false);
            assert_eq!(actor.session.consuming_offhand(), passes && off == Item::BREAD);
            actor.use_button(false);
            assert_eq!(actor.session.using(0), None);
            assert_eq!(actor.session.inventory.get(0), Some(main));
        }
    }
}

#[test]
fn a_passenger_and_a_player_on_foot_swing_only_the_hand_that_acts() {
    use voxelcraft::{
        content::{
            bundle::BUNDLE,
            item_use::UseAnimation::{Brush, Bundle, Eat},
        },
        session::hands::Hand::{Main, Off},
    };

    let mut audio = Audio::new(true, 0., "");
    let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
    world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    let target = IVec3::new(10, 145, 8);
    world.set_block(target, Block::STONE);
    let stone = Item::from_block(Block::STONE);
    for riding in [true, false] {
        for (main, off, food, cooling, swing, using) in [
            (Item::STICK, Item::BREAD, 8., false, None, Some(Eat)),
            (Item::BRUSH, Item::BREAD, 8., true, None, Some(Eat)),
            (Item::BRUSH, Item::BREAD, 8., false, None, Some(Brush)),
            (Item::STICK, Item::BREAD, 20., false, None, None),
            (Item::BREAD, BUNDLE, 20., false, Some(Off), Some(Bundle)),
            (Item::BRUSH, BUNDLE, 8., true, Some(Off), Some(Bundle)),
            (Item::SNOWBALL, Item::BREAD, 8., false, Some(Main), None),
            (Item::SNOWBALL, Item::BREAD, 8., true, None, Some(Eat)),
            (stone, Item::BREAD, 8., false, (!riding).then_some(Main), riding.then_some(Eat)),
        ] {
            world.set_block(target - IVec3::X, Block::AIR);
            let mut session = PlayerSession::new(PlayerId::HOST, DVec3::new(8.5, 144., 8.5));
            session.player.vehicle = riding.then_some(1);
            session.vitals.hunger.food = food;
            let stack = Stack::new(main, 1);
            session.inventory.slots[0] = Some(stack);
            session.inventory.offhand = Some(Stack::new(off, 1));
            if cooling {
                session.vitals.cooldowns.start(&stack, 20);
            }
            let mut actor = Actor {
                session: &mut session,
                body: &mut Body::default(),
                hand: &mut HandAnim::default(),
                world: &mut world,
                entities: &mut Entities::new(7),
                audio: &mut audio,
                gamerules: &GameRules::default(),
                sneaking: false,
                sprinting: false,
                others: &[],
                spear: None,
                requests: Vec::new(),
            };
            let what = format!("{main:?}, {off:?}, food={food}, cooling={cooling}, riding={riding}");
            actor.use_button(true);
            assert_eq!(actor.hand.swing_time().is_some(), swing == Some(Main), "{what}");
            assert_eq!(actor.hand.off_swing_time().is_some(), swing == Some(Off), "{what}");
            actor.act(true, 0.05, false);
            assert_eq!(actor.session.using(0).map(|u| u.animation), using, "{what}");
            assert_eq!(actor.session.consuming_offhand(), using == Some(Eat), "{what}");
            assert_eq!(
                actor.world.get_block(target - IVec3::X) == Some(Block::STONE),
                main == stone && !riding,
                "{what}"
            );
            actor.use_button(false);
            assert_eq!(actor.session.using(0), None, "released before the next tick: {what}");
        }
    }
}

#[test]
fn display_entities_the_interaction_answers_before_the_held_item_and_the_chest() {
    use voxelcraft::entity::display::{Body as DisplayBody, Kind};
    let mut audio = Audio::new(true, 0., "");
    for (item, response) in [(Item::APPLE, false), (Item::TURTLE_HELMET, true), (Item::BOW, false)] {
        let mut world = World::new_remote(Arc::new(Generator::new(17)), 2);
        world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        world.set_block(IVec3::new(11, 145, 8), Block::CHEST);
        let mut session = PlayerSession::new(PlayerId::HOST, DVec3::new(8.5, 144., 8.5));
        session.profile_uuid = voxelcraft::waypoints::player_uuid("Ada");
        session.player.yaw = 0.;
        session.player.pitch = 0.;
        session.inventory.slots[0] = Some(Stack::new(item, 1));
        session.vitals.hunger.food = 8.;
        let mut entities = Entities::new(1);
        entities.spawn_display(Kind::Interaction, DVec3::new(10., 145., 8.5));
        let DisplayBody::Interaction(i) = &mut entities.displays[0].body else { panic!() };
        i.response = response;
        let mut actor = Actor {
            session: &mut session,
            body: &mut Body::default(),
            hand: &mut HandAnim::default(),
            world: &mut world,
            entities: &mut entities,
            audio: &mut audio,
            gamerules: &GameRules::default(),
            sneaking: false,
            sprinting: false,
            others: &[],
            spear: None,
            requests: Vec::new(),
        };
        actor.use_button(true);
        assert_eq!(actor.hand.swing_time().is_some(), response);
        for _ in 0..6 {
            actor.act(true, 0.05, false);
        }
        actor.use_button(false);
        assert!(!actor.session.consuming() && !actor.session.drawing());
        assert_eq!(actor.session.inventory.get(0), Some(Stack::new(item, 1)));
        assert!(actor.requests.is_empty());
        actor.attack_button(true, false);
        actor.attack_button(false, false);
        let target = actor.entities.displays[0].interaction().unwrap();
        assert_eq!(target.attack.unwrap().player, actor.session.profile_uuid);
        assert_eq!(target.interaction.unwrap().player, actor.session.profile_uuid);
        assert_eq!(actor.world.get_block(IVec3::new(11, 145, 8)), Some(Block::CHEST));
    }
}

#[test]
fn spectator_use_reports_waiting_loot_and_only_opens_after_a_real_read() {
    let mut world = World::new_headless(Arc::new(Generator::new(42)), Default::default(), 2);
    world.load_test_column(glam::IVec2::ZERO, 0);
    let cell = IVec3::new(8, 145, 8);
    world.set_block(cell, Block::BARREL);
    world.set_container_loot(
        cell,
        Some(voxelcraft::inventory::extra::ContainerLoot {
            loot_table: "minecraft:chests/village/village_cartographer".into(),
            seed: 42,
        }),
    );
    let mut session = PlayerSession::new(PlayerId::HOST, DVec3::new(6.5, 144., 8.5));
    session.set_mode(voxelcraft::rules::GameMode::Spectator);
    let mut actor = Actor {
        session: &mut session,
        body: &mut Body::default(),
        hand: &mut HandAnim::default(),
        world: &mut world,
        entities: &mut Entities::new(42),
        audio: &mut Audio::new(true, 0., ""),
        gamerules: &GameRules::default(),
        sneaking: false,
        sprinting: false,
        others: &[],
        spear: None,
        requests: Vec::new(),
    };
    actor.use_button(true);
    actor.use_button(false);
    assert_eq!(actor.requests, [Request::Overlay("Unable to open. Loot not generated yet.".to_owned())]);
    assert!(actor.world.has_container_loot(cell));
    assert!(!actor.body.right_held);
    assert_eq!(actor.world.container_signal(cell), Some(1));
    actor.requests.clear();
    actor.use_button(true);
    assert_eq!(actor.requests, [Request::Open(Used::Screen { cell, block: Block::BARREL })]);
}

#[test]
fn statue_use_prevents_food_and_drink_start_but_sneaking_passes() {
    let mut audio = Audio::new(true, 0., "");
    for item in [Item::APPLE, Item::HONEY_BOTTLE] {
        for offhand in [false, true] {
            for (sneaking, mount) in [
                (false, None),
                (true, None),
                (false, Some(CartKind::Rideable)),
                (false, Some(CartKind::Boat { wood: 0, chest: false })),
            ] {
                let p = IVec3::new(10, 140, 10);
                let mut world = World::new_remote(Arc::new(Generator::new(263)), 2);
                world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
                let block = statue::item_block(Stage::Unaffected, false);
                world.set_block(p, block);
                let eye = DVec3::new(10.5, 141., 13.);
                let direction = (p.as_dvec3() + DVec3::splat(0.5) - eye).normalize();
                let mut session = PlayerSession::new(PlayerId::HOST, eye - DVec3::Y * EYE_HEIGHT);
                session.player.yaw = direction.z.atan2(direction.x) as f32;
                session.player.pitch = direction.y.asin() as f32;
                session.vitals.hunger.food = 8.;
                if offhand {
                    session.inventory.offhand = Some(Stack::new(item, 2));
                } else {
                    session.inventory.slots[0] = Some(Stack::new(item, 2));
                }
                let before = session.inventory.clone();
                let mut body = Body::default();
                let mut hand = HandAnim::default();
                let mut entities = Entities::new(263);
                if let Some(kind) = mount {
                    let id = entities.spawn_cart(kind, session.player.pos);
                    entities.cart_mut(id).unwrap().rider = Some(session.id);
                    session.player.vehicle = Some(id);
                }
                // v1.0 R15b (ENV-01b): riders use the statue as Java's do.
                let bypass = sneaking;
                let rules = GameRules::default();
                let mut actor = Actor {
                    session: &mut session,
                    body: &mut body,
                    hand: &mut hand,
                    world: &mut world,
                    entities: &mut entities,
                    audio: &mut audio,
                    gamerules: &rules,
                    sneaking,
                    sprinting: false,
                    others: &[],
                    spear: None,
                    requests: Vec::new(),
                };
                actor.use_button(true);
                assert_eq!(actor.world.get_block(p) == Some(block), bypass);
                for _ in 0..40 {
                    actor.act(true, 0.05, false);
                }
                if bypass {
                    assert_ne!(actor.session.inventory, before, "sneaking permits consumption");
                } else {
                    assert_eq!(actor.session.inventory, before, "statue use consumes this action");
                    assert!(!actor.session.consuming());
                }
                actor.use_button(false);
                if !bypass {
                    // A bite started away from the statue continues after the
                    // player looks at it; only starting use is intercepted.
                    actor.session.tick_consumption_either(0, true, actor.world, actor.entities).unwrap();
                    actor.body.right_held = true;
                    actor.act(true, 0.05, false);
                    assert!(actor.session.consuming());
                    assert!(actor.session.consumption_elapsed() >= 0.1);
                }
            }
        }
    }
}

/// v1.13 Track 14: the use button (mouse, controller, split screen, and a
/// host's LAN guests) places by the click's height and the player's look.
#[test]
fn the_use_button_places_trapdoors_rails_and_pillars_as_java() {
    use voxelcraft::datapack::game_loot::block_view;
    let stone = IVec3::new(10, 140, 10);
    let (south, top) = (DVec3::new(10.5, 140.7, 11.0), DVec3::new(10.5, 141.0, 10.5));
    let mut audio = Audio::new(true, 0., "");
    for (item, eye, point, side, wanted) in [
        ("oak trapdoor", south + DVec3::Z * 2.0, south, IVec3::Z, ("half", "top")),
        ("bone block", south + DVec3::Z * 2.0, south, IVec3::Z, ("axis", "z")),
        ("rail", top + DVec3::new(-1.5, 2.5, 0.0), top, IVec3::Y, ("shape", "east_west")),
        ("powered rail", top + DVec3::new(1.5, 2.5, 0.0), top, IVec3::Y, ("shape", "east_west")),
    ] {
        let mut world = World::new_remote(Arc::new(Generator::new(263)), 2);
        world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        world.set_block(stone, Block::STONE);
        let direction = (point - eye).normalize();
        let mut session = PlayerSession::new(PlayerId::HOST, eye - DVec3::Y * EYE_HEIGHT);
        session.player.yaw = direction.z.atan2(direction.x) as f32;
        session.player.pitch = direction.y.asin() as f32;
        session.inventory.slots[0] = Some(Stack::new(Item::from_name(item).unwrap(), 1));
        let mut actor = Actor {
            session: &mut session,
            body: &mut Body::default(),
            hand: &mut HandAnim::default(),
            world: &mut world,
            entities: &mut Entities::new(263),
            audio: &mut audio,
            gamerules: &GameRules::default(),
            sneaking: false,
            sprinting: false,
            others: &[],
            spear: None,
            requests: Vec::new(),
        };
        actor.use_button(true);
        actor.use_button(false);
        let there = block_view(actor.world.get_block(stone + side).unwrap());
        assert_eq!(there.property(wanted.0), Some(wanted.1), "{item}: {there:?}");
        assert_eq!(actor.session.inventory.get(0), None, "{item} was used up");
    }
}

/// `Consumable.startConsuming` answers `CONSUME`, which swings no arm
/// (`Minecraft.startUseItem`): eating and drinking, a stack's own
/// `consumable` like a potion's. A chest in front is opened with a swing,
/// whatever the hand holds.
#[test]
fn a_click_that_starts_a_meal_swings_nothing() {
    let mut audio = Audio::new(true, 0., "");
    let target = IVec3::new(10, 140, 10);
    for (held, chest, swings) in [
        ("bread", false, false),
        ("potion[potion_contents={potion:\"healing\"}]", false, false),
        ("milk_bucket", false, false),
        ("stick[consumable={}]", false, false),
        ("stick[consumable={animation:\"spyglass\"}]", false, false),
        ("stick[blocks_attacks={}]", false, false),
        ("stick[consumable={}]", true, true),
        ("bread", true, true),
    ] {
        let mut world = World::new_remote(Arc::new(Generator::new(263)), 2);
        world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        world.set_block(target, if chest { Block::CHEST } else { Block::STONE });
        let eye = DVec3::new(10.5, 141., 13.);
        let direction = (target.as_dvec3() + DVec3::splat(0.5) - eye).normalize();
        let mut session = PlayerSession::new(PlayerId::HOST, eye - DVec3::Y * EYE_HEIGHT);
        session.player.yaw = direction.z.atan2(direction.x) as f32;
        session.player.pitch = direction.y.asin() as f32;
        session.vitals.hunger.food = 8.;
        session.inventory.slots[0] = Some(voxelcraft::agent::item_argument::parse(held).unwrap());
        let mut actor = Actor {
            session: &mut session,
            body: &mut Body::default(),
            hand: &mut HandAnim::default(),
            world: &mut world,
            entities: &mut Entities::new(263),
            audio: &mut audio,
            gamerules: &GameRules::default(),
            sneaking: false,
            sprinting: false,
            others: &[],
            spear: None,
            requests: Vec::new(),
        };
        actor.use_button(true);
        assert_eq!(actor.hand.swing_time().is_some(), swings, "{held}, a chest: {chest}");
        if chest {
            let opened = actor.requests.iter().any(|r| matches!(r, Request::Open(_)));
            assert!(opened, "{held}: {:?}", actor.requests);
            continue;
        }
        for _ in 0..3 {
            actor.act(true, 0.05, false);
        }
        assert!(actor.hand.swing_time().is_none(), "{held}, held on");
        assert!(actor.session.using(0).is_some(), "{held}");
    }
}

/// `Minecraft.startUseItem` swings for a click a block answers, and not for
/// one that starts an item's use or that the item can't take (`CONSUME`,
/// `FAIL`), whether the item or the stack itself says how it is used.
#[test]
fn a_click_that_holds_an_item_up_swings_no_arm() {
    let own = |text: &str| voxelcraft::agent::item_argument::parse(text).unwrap();
    let chest = IVec3::new(12, 141, 10);
    let mut audio = Audio::new(true, 0., "");
    for (stack, food, at_chest, swings) in [
        (Stack::new(Item::BREAD, 2), 8., false, false),
        (Stack::new(Item::BREAD, 2), 8., true, true),
        (Stack::new(Item::BREAD, 2), 20., false, false),
        (Stack::new(Item::HONEY_BOTTLE, 2), 8., false, false),
        (Stack::new(Item::MILK_BUCKET, 1), 8., false, false),
        (own("stick[consumable={}]"), 8., false, false),
        (own("stick[consumable={}]"), 8., true, true),
        (own("stick[consumable={animation:\"none\"}]"), 8., false, false),
        (own("stick[blocks_attacks={}]"), 8., false, false),
        (Stack::new(Item::SHIELD, 1), 8., false, false),
    ] {
        let mut world = World::new_remote(Arc::new(Generator::new(263)), 2);
        world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        if at_chest {
            world.set_block(chest, Block::CHEST);
        }
        let mut session = PlayerSession::new(PlayerId::HOST, DVec3::new(10.5, 141.4 - EYE_HEIGHT, 10.5));
        session.player.on_ground = true;
        session.vitals.hunger.food = food;
        session.inventory.slots[0] = Some(stack);
        let mut actor = Actor {
            session: &mut session,
            body: &mut Body::default(),
            hand: &mut HandAnim::default(),
            world: &mut world,
            entities: &mut Entities::new(263),
            audio: &mut audio,
            gamerules: &GameRules::default(),
            sneaking: false,
            sprinting: false,
            others: &[],
            spear: None,
            requests: Vec::new(),
        };
        actor.use_button(true);
        let what = format!("{} at {food} by a chest: {at_chest}", stack.display_name());
        assert_eq!(actor.hand.swing_time().is_some(), swings, "{what}");
        if !swings {
            // Nor does it as the button is held.
            for _ in 0..12 {
                actor.act(true, 0.05, false);
                assert!(actor.hand.swing_time().is_none(), "{what}, held");
            }
        }
    }
}

/// `Minecraft.startUseItem` swings for what `PotionItem.useOn` answers: a
/// water bottle that turns the block to mud isn't drunk.
#[test]
fn a_water_bottle_that_makes_mud_swings_the_arm() {
    let mut audio = Audio::new(true, 0., "");
    let target = IVec3::new(12, 141, 10);
    for (block, swings) in [(Block::DIRT, true), (Block::STONE, false)] {
        let mut world = World::new_remote(Arc::new(Generator::new(263)), 2);
        world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        world.set_block(target, block);
        let mut session = PlayerSession::new(PlayerId::HOST, DVec3::new(10.5, 141.4 - EYE_HEIGHT, 10.5));
        session.inventory.slots[0] =
            Some(voxelcraft::agent::item_argument::parse("potion[potion_contents={potion:\"water\"}]").unwrap());
        let mut actor = Actor {
            session: &mut session,
            body: &mut Body::default(),
            hand: &mut HandAnim::default(),
            world: &mut world,
            entities: &mut Entities::new(263),
            audio: &mut audio,
            gamerules: &GameRules::default(),
            sneaking: false,
            sprinting: false,
            others: &[],
            spear: None,
            requests: Vec::new(),
        };
        actor.use_button(true);
        assert_eq!(
            actor.world.get_block(target) == Some(voxelcraft::world::overworld_blocks::MUD),
            swings,
            "{block:?}"
        );
        assert_eq!(actor.hand.swing_time().is_some(), swings, "{block:?}");
    }
}
