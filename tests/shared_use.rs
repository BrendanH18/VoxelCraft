//! The shared right-click chain (`PlayerSession::use_held`) through the CLI adapter.
use glam::{DVec3, IVec3};
use std::sync::Arc;
use voxelcraft::{
    agent::{Agent, Command},
    entity::{Entities, PlayerId},
    inventory::Stack,
    item::{Item, Tier, ToolKind},
    rules::GameMode,
    session::{
        PlayerSession,
        interact::{UseContext, Used},
    },
    world::{World, block::Block, chunk::ChunkData, terrain::Generator},
};

/// The block the player looks at, level with the eye, along +x.
const WALL: IVec3 = IVec3::new(7, 146, 4);

fn scene(item: Option<Item>) -> (World, PlayerSession, Entities) {
    let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
    world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    world.set_block(IVec3::new(4, 144, 4), Block::STONE);
    world.set_block(WALL, Block::STONE);
    let mut session = PlayerSession::new(PlayerId(6), DVec3::new(4.5, 145., 4.5));
    session.player.on_ground = true;
    session.inventory.slots[0] = item.map(|i| Stack::new(i, 1));
    (world, session, Entities::new(7))
}

fn use_held(s: &mut PlayerSession, w: &mut World, e: &mut Entities, sneaking: bool) -> Option<Used> {
    s.use_held(0, w, e, &UseContext { sneaking, others: &[], spare_block: false }).unwrap().map(|u| u.used)
}

#[test]
fn a_main_hand_charge_or_spyglass_takes_priority_over_an_offhand_brush() {
    use voxelcraft::weapons::{TRIDENT, spear};

    for main in [TRIDENT, spear(Tier::Iron), Item::SPYGLASS] {
        let (mut w, mut s, mut e) = scene(Some(main));
        s.inventory.offhand = Some(Stack::new(Item::BRUSH, 1));
        // The agent's held-use command goes straight to start_brushing.
        let mut agent = Agent::new(s.player.pos);
        agent.session = s;
        assert!(agent.execute(Command::Eat, &mut w, &mut e, &[]).is_err(), "{main:?}");
        assert!(!agent.session.brushing());
        // The shared click must also leave the main hand free to start its use.
        assert!(agent.execute(Command::Place, &mut w, &mut e, &[]).is_err(), "{main:?}");
        let s = &mut agent.session;
        assert!(!s.brushing());
        if main == Item::SPYGLASS {
            assert!(s.start_scoping(0, &w));
        } else {
            assert!(s.start_draw(0, &w, &mut e).is_some());
        }
    }
}

#[test]
fn a_trident_that_cannot_charge_leaves_the_offhand_brush_available() {
    use voxelcraft::{enchant::Enchantment, weapons::TRIDENT};

    let trident = Stack::new(TRIDENT, 1);
    let worn = Stack { damage: trident.durability().unwrap() - 1, ..trident };
    let dry = Stack { enchants: trident.enchants.with(Enchantment::Riptide, 1), ..trident };
    for (main, cooling) in [(worn, false), (dry, false), (trident, true)] {
        let (mut w, mut s, mut e) = scene(None);
        s.inventory.slots[0] = Some(main);
        s.inventory.offhand = Some(Stack::new(Item::BRUSH, 1));
        if cooling {
            s.vitals.cooldowns.start(&main, 20);
        }
        assert!(s.start_draw(0, &w, &mut e).is_none());
        assert_eq!(use_held(&mut s, &mut w, &mut e, false), Some(Used::BrushStarted));
        s.cancel_brushing();
        let mut agent = Agent::new(s.player.pos);
        agent.session = s;
        agent.execute(Command::Eat, &mut w, &mut e, &[]).unwrap();
        assert!(agent.session.brushing());
    }
}

#[test]
fn a_cooling_brush_or_bundle_cannot_start_in_either_hand() {
    for item in [Item::BRUSH, voxelcraft::content::bundle::BUNDLE] {
        for off in [false, true] {
            let (mut w, mut s, mut e) = scene(None);
            let stack = Stack::new(item, 1);
            s.inventory.slots[0] = (!off).then_some(stack);
            s.inventory.offhand = off.then_some(stack);
            s.vitals.cooldowns.start(&stack, 20);
            assert_eq!(use_held(&mut s, &mut w, &mut e, false), None, "{item:?}, off={off}");
            let mut agent = Agent::new(s.player.pos);
            agent.session = s;
            assert!(agent.execute(Command::Eat, &mut w, &mut e, &[]).is_err(), "{item:?}, off={off}");
            assert!(agent.using(0).is_none());
            agent.vitals.cooldowns.tick(1.);
            agent.execute(Command::Eat, &mut w, &mut e, &[]).unwrap();
            assert_eq!(agent.using(0).unwrap().off, off);
        }
    }
}

#[test]
fn a_brush_needs_a_block_that_leaves_the_click_to_the_item() {
    let (mut w, mut s, mut e) = scene(Some(Item::BRUSH));
    s.inventory.offhand = Some(Stack::new(voxelcraft::content::bundle::BUNDLE, 1));
    w.set_block(WALL, Block::AIR);
    assert_eq!(use_held(&mut s, &mut w, &mut e, false), Some(Used::BundleStarted));
    assert!(s.using(0).unwrap().off);
    s.stop_bundle_use(&mut e);
    w.set_block(WALL, Block::CHEST);
    assert!(matches!(use_held(&mut s, &mut w, &mut e, false), Some(Used::Screen { .. })));
    assert_eq!(use_held(&mut s, &mut w, &mut e, true), Some(Used::BrushStarted));
    assert!(!s.using(0).unwrap().off);
}

#[test]
fn brushes_and_bundles_choose_the_same_ready_hand_on_a_click_and_a_cli_hold() {
    use voxelcraft::{agent::item_argument::parse, content::bundle::BUNDLE};

    for item in ["brush", "bundle"] {
        let main = parse(&format!(r#"{item}[use_cooldown={{seconds:1,cooldown_group:"test:main"}}]"#)).unwrap();
        for off in [Item::BRUSH, BUNDLE] {
            for cooling in [false, true] {
                let (mut w, mut s, mut e) = scene(None);
                s.inventory.slots[0] = Some(main);
                s.inventory.offhand = Some(Stack::new(off, 1));
                if cooling {
                    s.vitals.cooldowns.start(&main, 20);
                }
                let expected = if cooling { off } else { main.item };
                let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
                let done = s.use_held(0, &mut w, &mut e, &ctx).unwrap().unwrap();
                let what = format!("{item}, off={off:?}, cooling={cooling}");
                assert_eq!(done.off_hand, cooling, "{what}");
                assert_eq!(done.used, if expected == BUNDLE { Used::BundleStarted } else { Used::BrushStarted });
                assert_eq!(s.using(0).unwrap().off, cooling, "{what}");
                s.cancel_brushing();
                s.stop_bundle_use(&mut e);
                let mut agent = Agent::new(s.player.pos);
                agent.session = s;
                agent.execute(Command::Eat, &mut w, &mut e, &[]).unwrap();
                assert_eq!(agent.using(0).unwrap().off, cooling, "{what}");
                assert_eq!(agent.item_in_use(0).unwrap().0.item, expected, "{what}");
            }
        }
    }
}

#[test]
fn a_cli_hold_only_empties_the_offhand_bundle_when_the_main_use_passes() {
    use voxelcraft::{content::bundle::BUNDLE, enchant::Enchantment, weapons::TRIDENT};

    let trident = Stack::new(TRIDENT, 1);
    let worn = Stack { damage: trident.durability().unwrap() - 1, ..trident };
    let dry = Stack { enchants: trident.enchants.with(Enchantment::Riptide, 1), ..trident };
    for main in
        [trident, Stack::new(voxelcraft::weapons::spear(Tier::Iron), 1), Stack::new(Item::SPYGLASS, 1), worn, dry]
    {
        for cooling in [false, true] {
            let (mut w, mut s, mut e) = scene(None);
            s.inventory.slots[0] = Some(main);
            s.inventory.offhand = Some(Stack::new(BUNDLE, 1));
            if cooling {
                s.vitals.cooldowns.start(&main, 20);
            }
            let mut agent = Agent::new(s.player.pos);
            agent.session = s;
            let passes = cooling || main == worn || main == dry;
            let result = agent.execute(Command::Eat, &mut w, &mut e, &[]);
            assert_eq!(result.is_ok(), passes, "{main:?}, cooling={cooling}: {result:?}");
            assert_eq!(agent.bundle_in_use(), passes);
        }
    }
}

#[test]
fn agent_block_and_eat_only_pass_a_main_hand_that_cannot_start_use() {
    use voxelcraft::{content::bundle::BUNDLE, enchant::Enchantment, weapons::TRIDENT};

    let trident = Stack::new(TRIDENT, 1);
    let worn = Stack { damage: trident.durability().unwrap() - 1, ..trident };
    let riptide = Stack { enchants: trident.enchants.with(Enchantment::Riptide, 1), ..trident };
    for (main, wet, cooling, passes) in [
        (trident, false, false, false),
        (worn, false, false, true),
        (riptide, true, false, false),
        (riptide, false, false, true),
        (trident, false, true, true),
        (Stack::new(Item::BRUSH, 1), false, true, true),
        (Stack::new(BUNDLE, 1), false, true, true),
    ] {
        for (off, command) in [(Item::SHIELD, Command::Block(6)), (Item::BREAD, Command::Eat)] {
            let (mut w, mut s, mut e) = scene(None);
            s.inventory.slots[0] = Some(main);
            s.inventory.offhand = Some(Stack::new(off, 1));
            s.vitals.hunger.food = 5.;
            s.player.in_water = wet;
            if cooling {
                s.vitals.cooldowns.start(&main, 4);
            }
            let mut agent = Agent::new(s.player.pos);
            agent.session = s;
            let result = agent.execute(command, &mut w, &mut e, &[]);
            assert_eq!(result.is_ok(), passes, "{main:?}, {off:?}, wet={wet}, cooling={cooling}: {result:?}");
            if passes {
                for _ in 0..if off == Item::SHIELD { 6 } else { 32 } {
                    agent.tick(&mut w, &mut e);
                }
                if off == Item::SHIELD {
                    assert!(agent.blocking());
                    assert!(agent.using(0).unwrap().off);
                } else {
                    assert_eq!(agent.inventory.offhand, None);
                    assert!(agent.vitals.hunger.food > 5.);
                }
            } else {
                assert_eq!(agent.inventory.offhand, Some(Stack::new(off, 1)));
                assert!(!agent.shield_raised() && !agent.consuming());
            }
            assert_eq!(agent.inventory.get(0), Some(main));
        }
    }
}

#[test]
fn a_cli_block_keeps_the_shield_up_when_the_meal_cooldown_ends() {
    use voxelcraft::content::chorus::CHORUS_FRUIT;

    let (mut w, mut s, mut e) = scene(Some(CHORUS_FRUIT));
    s.inventory.offhand = Some(Stack::new(Item::SHIELD, 1));
    s.vitals.chorus_cooldown = 0.1;
    let mut agent = Agent::new(s.player.pos);
    agent.session = s;
    agent.execute(Command::Block(40), &mut w, &mut e, &[]).unwrap();
    for tick in 1..=40 {
        agent.tick(&mut w, &mut e);
        assert!(!agent.consuming(), "chewing while blocking on tick {tick}");
        assert_eq!(agent.using(0).map(|u| (u.off, u.ticks)), Some((true, tick)));
    }
    assert!(!agent.item_cooling_down(0));
    assert!(agent.blocking());
    assert_eq!(agent.meal_in_hands(0, &w), None);
    assert!(agent.consumption_duration(0).is_err());
    assert!(agent.consumption_duration_either(0, &w).is_err());
    assert!(agent.tick_consumption(0, true, &mut e).is_err());
    assert!(agent.tick_consumption_either(0, true, &w, &mut e).is_err());
    assert_eq!(agent.inventory.get(0), Some(Stack::new(CHORUS_FRUIT, 1)));
    agent.tick(&mut w, &mut e);
    assert!(!agent.shield_raised());
    agent.execute(Command::Eat, &mut w, &mut e, &[]).unwrap();
    agent.tick(&mut w, &mut e);
    assert!(agent.consuming() && !agent.consuming_offhand());
}

#[test]
fn a_horns_own_cooldown_does_not_free_the_offhand_to_drink() {
    let (mut w, mut s, mut e) = scene(Some(Item::GOAT_HORN));
    s.inventory.offhand = Some(Stack::new(Item::MILK_BUCKET, 1));
    assert!(matches!(use_held(&mut s, &mut w, &mut e, false), Some(Used::HornPlayed { .. })));
    assert!(s.tooting() && s.item_cooling_down(0));
    assert!(s.tick_consumption_either(0, true, &w, &mut e).is_err());
    assert!(s.tooting() && !s.consuming());
    s.tick_tooting(0, false);
    s.tick_consumption_either(0, true, &w, &mut e).unwrap();
    assert!(s.consuming_offhand());
}

#[test]
fn an_offhand_meal_finishes_before_the_ready_main_hand_can_eat() {
    let (w, mut s, mut e) = scene(Some(Item::BREAD));
    let main = s.inventory.get(0).unwrap();
    s.vitals.cooldowns.start(&main, 2);
    s.vitals.hunger.food = 5.;
    s.inventory.offhand = Some(Stack::new(Item::DRIED_KELP, 1));
    for tick in 1..=16 {
        if tick == 3 {
            assert!(!s.item_cooling_down(0));
            assert!(s.tick_consumption(0, true, &mut e).is_err(), "the main hand cannot take over this bite");
        }
        let step = s.tick_consumption_either(0, true, &w, &mut e).unwrap();
        assert_eq!(step.meal.unwrap().item, Item::DRIED_KELP);
        assert_eq!(step.completed.is_some(), tick == 16);
        s.vitals.cooldowns.tick(0.05);
    }
    assert_eq!(s.inventory.get(0), Some(main));
    assert!(s.inventory.offhand.is_none());
    let step = s.tick_consumption_either(0, true, &w, &mut e).unwrap();
    assert_eq!(step.meal.unwrap().item, Item::BREAD);
    assert_eq!(s.using(0).map(|u| (u.off, u.ticks)), Some((false, 1)));
}

#[test]
fn containers_report_screens_and_sneaking_builds_against_them() {
    let (mut w, mut s, mut e) = scene(Some(Item::from_block(Block::STONE)));
    w.set_block(WALL, Block::CRAFTING_TABLE);
    assert_eq!(
        use_held(&mut s, &mut w, &mut e, false),
        Some(Used::Screen { cell: WALL, block: Block::CRAFTING_TABLE })
    );
    assert_eq!(s.inventory.get(0).map(|s| s.count), Some(1), "opening a screen spends nothing");
    assert!(matches!(use_held(&mut s, &mut w, &mut e, true), Some(Used::Placed(_))));
    assert_eq!(w.get_block(WALL - IVec3::X), Some(Block::STONE));
}

#[test]
fn doors_toggle_for_every_adapter_including_the_cli() {
    let door = Item::from_name("oak_door").unwrap();
    let (mut w, mut s, mut e) = scene(Some(door));
    // Stand the door on the floor in front of the player, then use it bare-handed.
    w.set_block(WALL, Block::AIR);
    for x in 4..9 {
        w.set_block(IVec3::new(x, 144, 4), Block::STONE);
    }
    s.player.pitch = -0.68;
    assert!(matches!(use_held(&mut s, &mut w, &mut e, false), Some(Used::Placed(_))));
    let placed = (5..8).map(|x| IVec3::new(x, 145, 4)).find(|c| w.get_block(*c).is_some_and(Block::is_door)).unwrap();
    s.player.pitch = 0.0;
    s.inventory.slots[0] = None;
    let closed = w.get_block(placed).unwrap();
    // The CLI opens it through the shared rule...
    let mut cli = Agent::new(s.player.pos);
    cli.session.player.yaw = s.player.yaw;
    cli.session.player.pitch = 0.0;
    cli.execute(Command::Place, &mut w, &mut e, &[]).unwrap();
    assert_ne!(w.get_block(placed), Some(closed));
    // ...and the session closes it again, aiming across the swung-open panel.
    let open = w.get_block(placed).unwrap();
    let base = s.player.yaw;
    let toggled = (0..25).find_map(|k| {
        s.player.yaw = base + (k as f32 - 12.0) * 0.05;
        use_held(&mut s, &mut w, &mut e, false).filter(|u| matches!(u, Used::Door { .. }))
    });
    assert_eq!(toggled.map(|u| matches!(u, Used::Door { open: Some(false), .. })), Some(true), "{open:?}");
    assert_eq!(w.get_block(placed), Some(closed));
}

#[test]
fn flint_and_steel_ignites_and_primes_tnt_spending_durability_in_survival() {
    let flint = Some(Item::FLINT_AND_STEEL);
    let (mut w, mut s, mut e) = scene(flint);
    s.player.pitch = -1.5;
    let down = s.block_target(&w).unwrap();
    assert_eq!(down, (IVec3::new(4, 144, 4), IVec3::Y));
    let lit = use_held(&mut s, &mut w, &mut e, false);
    assert_eq!(lit, Some(Used::Ignited { cell: IVec3::new(4, 145, 4), portal: false, charge: false }));
    assert!(w.get_block(IVec3::new(4, 145, 4)).is_some_and(Block::is_fire));
    assert_eq!(s.inventory.get(0).unwrap().damage, 1);

    let (mut w, mut s, mut e) = scene(flint);
    w.set_block(WALL, Block::TNT);
    s.set_mode(GameMode::Creative);
    assert_eq!(use_held(&mut s, &mut w, &mut e, false), Some(Used::TntPrimed { cell: WALL }));
    assert_eq!(w.get_block(WALL), Some(Block::AIR));
    assert_eq!(s.inventory.get(0).unwrap().damage, 0, "Creative does not wear the tool");
}

#[test]
fn hoes_till_and_shovels_make_paths_under_open_air_only() {
    for (tool, made, used) in [
        (ToolKind::Hoe, Block::FARMLAND, Used::Tilled { cell: IVec3::new(4, 144, 4) }),
        (ToolKind::Shovel, Block::DIRT_PATH, Used::Path { cell: IVec3::new(4, 144, 4) }),
    ] {
        let (mut w, mut s, mut e) = scene(Some(Item::tool(tool, Tier::Iron)));
        w.set_block(IVec3::new(4, 144, 4), Block::GRASS);
        s.player.pos.x = 4.5;
        s.player.pitch = -1.5;
        assert_eq!(use_held(&mut s, &mut w, &mut e, false), Some(used));
        assert_eq!(w.get_block(IVec3::new(4, 144, 4)), Some(made));
        assert_eq!(s.inventory.get(0).unwrap().damage, 1);
    }
}

#[test]
fn the_cli_no_longer_places_against_screens_and_reports_why() {
    let (mut w, s, mut e) = scene(Some(Item::from_block(Block::STONE)));
    w.set_block(WALL, Block::CRAFTING_TABLE);
    let mut cli = Agent::new(s.player.pos);
    cli.session.inventory = s.inventory.clone();
    let err = cli.execute(Command::Place, &mut w, &mut e, &[]).unwrap_err();
    assert!(err.contains("screen"), "{err}");
    assert_eq!(w.get_block(WALL - IVec3::X), Some(Block::AIR));
}

#[test]
fn bows_draw_in_ticks_shoot_on_release_and_let_go_when_the_slot_changes() {
    use voxelcraft::session::ranged::{FULL_DRAW_TICKS, Ranged};
    let (w, mut s, mut e) = scene(Some(Item::BOW));
    s.inventory.slots[1] = Some(Stack::new(Item::ARROW, 2));
    s.inventory.slots[2] = Some(Stack::new(Item::BOW, 1));
    assert!(matches!(s.start_draw(0, &w, &mut e), Some(shot) if shot.ranged == Ranged::Drawing));
    for _ in 0..FULL_DRAW_TICKS {
        assert_eq!(s.tick_draw(0, true, &w, &mut e), None);
    }
    assert_eq!(s.draw_power(0), Some(1.0));
    let shot = s.release_draw(0, &w, &mut e).unwrap();
    assert!(matches!(shot.ranged, Ranged::ArrowShot { power, .. } if power == 1.0));
    assert_eq!(s.inventory.get(1).unwrap().count, 1, "one arrow spent");
    assert_eq!(s.inventory.get(0).unwrap().damage, 1, "the bow wears");
    assert_eq!(e.arrows.len(), 1);

    // Selecting another bow lets the string go without shooting.
    s.start_draw(0, &w, &mut e).unwrap();
    for _ in 0..FULL_DRAW_TICKS {
        s.tick_draw(0, true, &w, &mut e);
    }
    assert_eq!(s.tick_draw(2, true, &w, &mut e), None);
    assert!(!s.drawing());
    assert_eq!(s.release_draw(2, &w, &mut e), None);
    assert_eq!(e.arrows.len(), 1);
}

#[test]
fn crossbows_load_after_twenty_five_ticks_and_fire_on_the_next_use() {
    use voxelcraft::session::ranged::{CROSSBOW_CHARGE_TICKS, Ranged};
    let (w, mut s, mut e) = scene(Some(Item::CROSSBOW));
    s.inventory.slots[1] = Some(Stack::new(Item::ARROW, 1));
    s.start_draw(0, &w, &mut e).unwrap();
    // v1.0 R16c: the charge reports only `onUseTick`'s start and middle
    // sounds until it loads.
    for _ in 0..CROSSBOW_CHARGE_TICKS - 1 {
        let charging = s.tick_draw(0, true, &w, &mut e);
        assert!(charging.is_none_or(|c| matches!(c.ranged, Ranged::CrossbowCharging { .. })), "{charging:?}");
    }
    let loaded = s.tick_draw(0, true, &w, &mut e).unwrap();
    assert!(matches!(loaded.ranged, Ranged::CrossbowLoaded { .. }));
    assert_eq!(s.inventory.get(0).unwrap().item, Item::CHARGED_CROSSBOW);
    assert_eq!(s.inventory.get(1), None, "loading spends the arrow");
    let fired = s.start_draw(0, &w, &mut e).unwrap();
    assert!(matches!(fired.ranged, Ranged::CrossbowFired { .. }));
    assert_eq!(s.inventory.get(0).unwrap().item, Item::CROSSBOW);
    assert_eq!(e.arrows.len(), 1);
}

/// Solid neighbors on every side of `WALL` but the player's, so a mounted block stays attached.
fn support_all_but_the_viewer_side(w: &mut World) {
    for d in [IVec3::X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z] {
        w.set_block(WALL + d, Block::STONE);
    }
}

#[test]
fn adventure_uses_redstone_and_composters_without_build_permission() {
    use voxelcraft::world::{composter, redstone_blocks as r};
    let mount = (1..7).find(|m| r::support(*m) == IVec3::X).unwrap();
    for block in [r::lever(mount, false), r::button(mount, false, false), composter::state(8)] {
        let (mut w, mut s, mut e) = scene(None);
        support_all_but_the_viewer_side(&mut w);
        w.set_block(WALL, block);
        s.set_mode(GameMode::Adventure);
        assert!(
            matches!(use_held(&mut s, &mut w, &mut e, false), Some(Used::Redstone { .. } | Used::Composter { .. })),
            "{block:?}"
        );
    }
}

#[test]
fn blocks_claim_throwables_and_bow_use_but_full_cake_passes_to_items() {
    use voxelcraft::world::redstone_blocks as r;
    let (mut w, mut s, mut e) = scene(Some(Item::SNOWBALL));
    support_all_but_the_viewer_side(&mut w);
    let mount = (1..7).find(|m| r::support(*m) == IVec3::X).unwrap();
    w.set_block(WALL, r::lever(mount, false));
    assert!(matches!(use_held(&mut s, &mut w, &mut e, false), Some(Used::Redstone { .. })));
    assert_eq!(s.inventory.get(0).unwrap().count, 1);
    s.inventory.slots[0] = Some(Stack::new(Item::BOW, 1));
    s.inventory.slots[1] = Some(Stack::new(Item::ARROW, 1));
    assert!(s.start_draw(0, &w, &mut e).is_none());
    s.player.sneaking = true;
    assert!(s.start_draw(0, &w, &mut e).is_some());
    s.cancel_draw();
    s.player.sneaking = false;
    w.set_block(WALL - IVec3::Y, Block::STONE);
    w.set_block(WALL, Block::cake(0));
    s.player.pos.y = 144.5;
    s.inventory.slots[0] = Some(Stack::new(Item::SNOWBALL, 2));
    s.vitals.hunger.food = 18.;
    assert!(matches!(use_held(&mut s, &mut w, &mut e, false), Some(Used::CakeBitten { .. })));
    assert_eq!(s.inventory.get(0).unwrap().count, 2);
    assert!(matches!(use_held(&mut s, &mut w, &mut e, false), Some(Used::ProjectileThrown { .. })));
    assert_eq!(s.inventory.get(0).unwrap().count, 1);
    assert_eq!(w.get_block(WALL), Some(Block::cake(1)));
}

/// Java `BellBlock.isProperHit`: no ring from the top or bottom face, nor from
/// the beam above 0.8124; the click then passes on to the held item.
#[test]
fn bells_ring_only_for_proper_hits_and_other_clicks_pass_to_the_held_item() {
    use voxelcraft::world::bell_states::{Attach, state};
    use voxelcraft::world::block::Facing;
    // v1.2 Track 6: `isProperHit` takes a floor bell's sides on its
    // facing's axis only; this click runs east, so a bell facing south
    // passes it to the held stone.
    let (mut w, mut s, mut e) = scene(Some(Item::from_block(Block::STONE)));
    w.set_block(WALL, state(Attach::Floor, Facing::South));
    assert!(matches!(use_held(&mut s, &mut w, &mut e, false), Some(Used::Placed(_))));
    let (mut w, mut s, mut e) = scene(Some(Item::from_block(Block::STONE)));
    let bell = state(Attach::Floor, Facing::East);
    w.set_block(WALL, bell);
    // Level with the bell body (eye 0.62 into the cell).
    assert_eq!(use_held(&mut s, &mut w, &mut e, false), Some(Used::Redstone { cell: WALL }));
    // Eye at 0.92 of the cell: the beam, so the stone is placed instead.
    s.player.pos.y += 0.3;
    assert!(matches!(use_held(&mut s, &mut w, &mut e, false), Some(Used::Placed(_))));
    assert_eq!(w.get_block(WALL), Some(bell));
    // Looking down onto the top face.
    let (mut w, mut s, mut e) = scene(Some(Item::from_block(Block::STONE)));
    w.set_block(WALL, bell);
    s.player.pos = DVec3::new(7.5, 148., 4.5);
    s.player.pitch = -std::f32::consts::FRAC_PI_2 + 0.01;
    s.player.on_ground = true;
    assert!(matches!(use_held(&mut s, &mut w, &mut e, false), Some(Used::Placed(_))));
    assert_eq!(w.get_block(WALL), Some(bell));
}

#[test]
fn bell_priority_and_ringing_use_the_same_face_from_inside_the_shape() {
    use voxelcraft::world::bell_states::{Attach, state};
    use voxelcraft::world::block::Facing;

    let (mut w, mut s, mut e) = scene(Some(Item::WHEAT));
    s.player.pos.x = 7.5;
    w.set_block(WALL, state(Attach::Floor, Facing::East));
    let hit = s.block_hit_with(&w, 0).unwrap();
    assert_eq!((hit.cell, hit.normal), (WALL, IVec3::NEG_X));
    assert!(s.block_takes_use(0, &w, false));
    assert_eq!(use_held(&mut s, &mut w, &mut e, false), Some(Used::Redstone { cell: WALL }));
    w.set_block(WALL, state(Attach::Floor, Facing::South));
    assert!(!s.block_takes_use(0, &w, false));
}

/// Java 26.4.1 BellBlock.onHit takes both the side and height from the
/// outline. This ray enters the cell from the north at x=0.1, then hits the
/// west face of the floor bell at x=0.25.
#[test]
fn an_oblique_bell_click_swings_from_the_struck_face() {
    use voxelcraft::world::bell_states::{Attach, state};
    use voxelcraft::world::block::Facing;

    let (mut w, mut s, mut e) = scene(None);
    w.set_block(WALL, state(Attach::Floor, Facing::East));
    s.player.pos = WALL.as_dvec3() + DVec3::new(-1.9, -1.0, -2.0);
    s.player.yaw = std::f32::consts::FRAC_PI_4;
    let (eye, dir) = (s.player.eye(), s.player.forward().as_dvec3());
    assert_eq!(w.bell_hit_face(WALL, eye, dir), Some(Facing::West));
    assert!(w.bell_hit_rings(WALL, eye, dir));
    assert_eq!(use_held(&mut s, &mut w, &mut e, false), Some(Used::Redstone { cell: WALL }));
    assert_eq!(w.bell_shakes().next().unwrap().1.direction, Facing::West);
    // A ray can also cross the entire cell beside a suspended bell.
    w.set_block(WALL, state(Attach::Ceiling, Facing::East));
    let beside = WALL.as_dvec3() + DVec3::new(0.1, 0.5, -2.0);
    assert_eq!(w.bell_hit_face(WALL, beside, DVec3::Z), None);
    assert!(!w.bell_hit_rings(WALL, beside, DVec3::Z));
}

/// Entity clicks use the entity interaction range (3, or 5 in Creative), not the
/// block range, and a nearer block still hides the animal.
#[test]
fn animal_clicks_use_the_entity_interaction_range() {
    use voxelcraft::entity::MobKind;
    for (mode, x, fed) in [
        (GameMode::Survival, 7.5, true),
        (GameMode::Survival, 9.5, false),
        (GameMode::Creative, 9.5, true),
        (GameMode::Creative, 11.5, false),
    ] {
        let (mut w, mut s, mut e) = scene(Some(Item::WHEAT));
        w.set_block(WALL, Block::AIR);
        s.set_mode(mode);
        e.spawn(MobKind::Cow, DVec3::new(x, 145.5, 4.5));
        let used = s
            .use_held(0, &mut w, &mut e, &UseContext { sneaking: false, others: &[], spare_block: false })
            .ok()
            .flatten()
            .map(|u| u.used);
        assert_eq!(used == Some(Used::Animal), fed, "{mode:?} at {x}: {used:?}");
    }
    // A wall closer than the cow stops the click.
    let (mut w, mut s, mut e) = scene(Some(Item::WHEAT));
    e.spawn(MobKind::Cow, DVec3::new(7.5, 145.5, 4.5));
    w.set_block(WALL - IVec3::X * 2, Block::STONE);
    w.set_block(WALL - IVec3::X * 2 - IVec3::Y, Block::STONE);
    let used = s
        .use_held(0, &mut w, &mut e, &UseContext { sneaking: false, others: &[], spare_block: false })
        .ok()
        .flatten()
        .map(|u| u.used);
    assert_ne!(used, Some(Used::Animal));
}

/// Java 26.4.1 LocalPlayer.pick requires the mob's near face to precede
/// the first outline hit. A floor bell facing east begins 4/16 into WALL.
#[test]
fn targeting_feeding_and_melee_agree_at_the_block_outline() {
    use voxelcraft::entity::MobKind;
    use voxelcraft::session::combat::{Outcome, Target};
    use voxelcraft::world::block::Facing;

    let bell = Block::BELL.with_facing(Facing::East);
    for (block, near_x, visible) in [
        (Block::STONE, 7.1, false),
        (bell, 7.1, true),
        (bell, 7.25, false),
        (bell, 7.4, false),
        (Block::AIR, 7.5, false),
    ] {
        let (mut w, mut s, mut e) = scene(Some(Item::WHEAT));
        w.set_block(WALL, block);
        e.spawn(MobKind::Cow, DVec3::new(7.5, 145.5, 4.5));
        e.mobs[0].pos.x = near_x + e.mobs[0].shape().half_width;
        assert_eq!(s.mob_target_with(&w, &e, 0).is_some(), visible, "{block:?} at {near_x}");
        assert_eq!(s.targets_mob_or_end_fight(&w, &e, 0), visible, "mining at {block:?}, {near_x}");
        let click = s.use_held(0, &mut w, &mut e, &UseContext { sneaking: false, others: &[], spare_block: false });
        // A click on the stone falls through to trying to place the wheat.
        let used = match click {
            Err("selected item cannot be placed") if block == Block::STONE => None,
            result => result.unwrap().map(|u| u.used),
        };
        assert_eq!(used == Some(Used::Animal), visible, "{block:?} at {near_x}: {used:?}");
        assert_eq!(s.inventory.get(0).is_none(), visible);
        let attack = s.attack(0, &w, &mut e, false).unwrap();
        assert_eq!(matches!(attack, Outcome::Hit { target: Target::Mob(0), .. }), visible, "{attack:?}");
    }
}

#[test]
fn an_entity_enclosing_the_eye_is_nearer_than_an_inside_block_hit() {
    use voxelcraft::entity::MobKind;
    use voxelcraft::session::combat::{Outcome, Target};

    let (mut w, mut s, mut e) = scene(Some(Item::WHEAT));
    let eye = s.player.eye();
    w.set_block(eye.floor().as_ivec3(), Block::COBWEB);
    e.spawn(MobKind::Cow, eye - DVec3::Y * 0.6);
    // A geometric query (including the mod SDK) has no entry face.
    let raw = w.raycast_hit(eye, DVec3::X, s.mode.block_reach()).unwrap();
    assert_eq!((raw.point, raw.normal), (eye, IVec3::ZERO));
    let hit = s.block_hit_with(&w, 0).unwrap();
    assert_eq!(hit.normal, IVec3::NEG_X);
    assert!((hit.point.distance(eye) - 0.001 * s.mode.block_reach()).abs() < 1e-9);
    assert_eq!(s.mob_target_with(&w, &e, 0), Some(0));
    assert!(s.targets_mob_or_end_fight(&w, &e, 0));
    assert_eq!(use_held(&mut s, &mut w, &mut e, false), Some(Used::Animal));
    assert!(matches!(s.attack(0, &w, &mut e, false), Ok(Outcome::Hit { target: Target::Mob(0), .. })));

    e.mobs[0].pos.x += 1.5;
    assert_eq!(s.mob_target_with(&w, &e, 0), None, "a mob beyond the web remains blocked");
}

#[test]
fn both_reach_limits_use_the_same_inside_probe_for_picking_and_attacking() {
    use voxelcraft::entity::{MobKind, attributes};
    use voxelcraft::session::combat::{Outcome, Target};

    // The eye is leaving the web. Only a probe along the longer ray
    // clears it, whichever interaction attribute supplies that range.
    for (block_range, gap) in [(4.5, 0.0035), (1.0, 0.002)] {
        let (mut w, mut s, mut e) = scene(Some(Item::WHEAT));
        s.vitals.attributes.set_base(attributes::by_id("block_interaction_range").unwrap(), block_range);
        s.player.pos.x = 5.0 - gap;
        let web = s.player.eye().floor().as_ivec3();
        w.set_block(web, Block::COBWEB);
        e.spawn(MobKind::Cow, DVec3::new(6., 145.5, 4.5));
        let block = (block_range > 2.5).then_some(WALL);
        assert_eq!(s.block_hit(&w).map(|h| h.cell), block);
        assert_eq!(s.block_hit_with(&w, 0).map(|h| h.cell), block);
        assert_eq!(s.crosshair_with(&w, 0).block.map(|h| h.cell), block);
        assert_eq!(s.mob_target(&w, &e), Some(0));
        assert_eq!(s.mob_target_with(&w, &e, 0), Some(0));
        assert!(s.targets_mob_or_end_fight(&w, &e, 0));
        assert_eq!(use_held(&mut s, &mut w, &mut e, false), Some(Used::Animal));
        assert!(matches!(s.attack(0, &w, &mut e, false), Ok(Outcome::Hit { target: Target::Mob(0), .. })));

        s.player.pos.x = 4.995;
        assert_eq!(s.block_hit_with(&w, 0).unwrap().cell, web);
        assert_eq!(s.mob_target_with(&w, &e, 0), None);
    }
}

#[test]
fn cli_milks_a_cow_between_the_cell_centre_and_a_far_side_door() {
    use voxelcraft::entity::MobKind;
    use voxelcraft::world::block::Facing;

    let (mut w, s, mut e) = scene(None);
    let mut agent = Agent::new(s.player.pos);
    agent.inventory.slots[0] = Some(Stack::new(Item::BUCKET, 1));
    let cell = WALL - IVec3::X;
    let door = Block::door(Facing::East, false, false);
    w.set_block(cell, door);
    assert_eq!(agent.session.block_hit(&w).unwrap().point.x, 6.8125);
    e.spawn(MobKind::Cow, DVec3::new(7.1, 145.5, 4.5));
    agent.execute(Command::Place, &mut w, &mut e, &[]).unwrap();
    assert_eq!(agent.inventory.get(0).unwrap().item, Item::MILK_BUCKET);
    assert_eq!(w.get_block(cell), Some(door));
}

#[test]
fn holding_light_or_scaffolding_changes_the_outline_for_attacks_too() {
    use voxelcraft::entity::MobKind;
    use voxelcraft::session::combat::Outcome;
    use voxelcraft::world::scaffolding::SCAFFOLDING;

    for (block, item) in [(Block::LIGHT, Item::from_block(Block::LIGHT)), (SCAFFOLDING, Item::SCAFFOLDING)] {
        let (mut w, mut s, mut e) = scene(None);
        w.set_block(WALL, block);
        e.spawn(MobKind::Cow, DVec3::new(7.6, 145.5, 4.5));
        s.inventory.offhand = Some(Stack::new(item, 1));
        assert!(s.block_hit_with(&w, 0).is_none());
        assert_eq!(s.mob_target_with(&w, &e, 0), Some(0));
        s.inventory.swap_offhand(0);
        assert_eq!(s.block_hit_with(&w, 0).unwrap().cell, WALL);
        assert_eq!(s.mob_target_with(&w, &e, 0), None);
        assert!(matches!(s.attack(0, &w, &mut e, false), Ok(Outcome::Missed { .. })));
    }
}

#[test]
fn placing_from_the_offhand_cannot_give_scaffolding_a_full_outline() {
    use voxelcraft::world::scaffolding::{SCAFFOLDING, is_scaffolding};
    for spawn in [None, Some((WALL, 0))] {
        let (mut w, mut s, mut e) = scene(None);
        w.set_block(WALL - IVec3::Y, Block::STONE);
        w.set_block(WALL, SCAFFOLDING);
        let stack = Some(Stack::new(Item::SCAFFOLDING, 2));
        s.inventory.offhand = stack;
        s.protected_spawn = spawn;
        assert!(s.block_hit_with(&w, 0).is_none());
        assert!(s.debug_block_hit(&w, 0, 20.).is_none());
        let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
        assert!(!matches!(s.use_held(0, &mut w, &mut e, &ctx), Ok(Some(_))));
        assert_eq!(s.inventory.offhand, stack);
        assert_eq!(w.get_block(WALL + IVec3::Y), Some(Block::AIR));

        s.inventory.swap_offhand(0);
        assert_eq!(s.debug_block_hit(&w, 0, 20.).unwrap().cell, WALL);
        if spawn.is_some() {
            assert_eq!(s.use_held(0, &mut w, &mut e, &ctx).unwrap_err(), "that block is under spawn protection");
            assert_eq!(s.inventory.get(0), stack);
        } else {
            assert!(matches!(use_held(&mut s, &mut w, &mut e, false), Some(Used::Placed(_))));
            assert!(w.get_block(WALL + IVec3::Y).is_some_and(is_scaffolding));
        }
    }
}

#[test]
fn a_block_outside_block_reach_still_occludes_a_longer_entity_reach() {
    use voxelcraft::entity::{MobKind, attributes};
    let (mut w, mut s, mut e) = scene(Some(Item::WHEAT));
    s.vitals.attributes.set_base(attributes::by_id("block_interaction_range").unwrap(), 1.0);
    e.spawn(MobKind::Cow, DVec3::new(7.6, 145.5, 4.5));
    assert_eq!(s.block_target(&w), None);
    assert_eq!(s.mob_target(&w, &e), None);
    assert_ne!(use_held(&mut s, &mut w, &mut e, false), Some(Used::Animal));
    w.set_block(WALL, Block::AIR);
    assert_eq!(s.mob_target(&w, &e), Some(0));
    assert_eq!(use_held(&mut s, &mut w, &mut e, false), Some(Used::Animal));
}

#[test]
fn fence_knots_follow_entity_reach_even_when_block_reach_is_different() {
    use voxelcraft::entity::{MobKind, attributes, leash::Leash};
    use voxelcraft::session::combat::{Outcome, Target};
    for (short_range, can_hit) in [("block_interaction_range", true), ("entity_interaction_range", false)] {
        let (mut w, mut s, mut e) = scene(None);
        s.vitals.attributes.set_base(attributes::by_id(short_range).unwrap(), 1.0);
        w.set_block(WALL, Block::OAK_FENCE);
        e.spawn(MobKind::Cow, DVec3::new(9., 145.5, 4.5));
        e.mobs[0].leash = Some(Leash::Fence(WALL));
        let hit = s.attack(0, &w, &mut e, false).unwrap();
        assert_eq!(matches!(hit, Outcome::Hit { target: Target::FenceKnot, .. }), can_hit);
        assert_eq!(e.has_fence_knot(WALL), !can_hit);
    }
}

#[test]
fn a_mob_must_be_in_front_of_the_fence_post_to_mask_its_knot() {
    use voxelcraft::entity::{MobKind, leash::Leash};
    use voxelcraft::session::combat::{Outcome, Target};

    for (near_x, target) in [(7.2, Target::Mob(0)), (7.45, Target::FenceKnot)] {
        let (mut w, mut s, mut e) = scene(None);
        w.set_block(WALL, Block::OAK_FENCE);
        e.spawn(MobKind::Cow, DVec3::new(7.5, 145.5, 4.5));
        e.mobs[0].pos.x = near_x + e.mobs[0].shape().half_width;
        e.mobs[0].leash = Some(Leash::Fence(WALL));
        let hit = s.attack(0, &w, &mut e, false).unwrap();
        assert!(matches!(hit, Outcome::Hit { target: got, .. } if got == target), "{near_x}: {hit:?}");
        assert_eq!(e.has_fence_knot(WALL), target == Target::Mob(0));
    }
}

#[test]
fn bucket_capture_cannot_reach_inside_a_block_or_beyond_entity_range() {
    use voxelcraft::entity::MobKind;
    use voxelcraft::survival_items::bucket::Effect;
    for (block, near_x, captured) in [
        (Block::STONE, 7.1, false),
        (Block::CRAFTING_TABLE, 6.9, true),
        (Block::AIR, 7.1, true),
        (Block::AIR, 7.6, false),
    ] {
        let (mut w, mut s, mut e) = scene(Some(Item::WATER_BUCKET));
        w.set_block(WALL, block);
        e.spawn(MobKind::Cod, DVec3::new(7.5, 146.5, 4.5));
        e.mobs[0].pos.x = near_x + e.mobs[0].shape().half_width;
        let used = use_held(&mut s, &mut w, &mut e, false);
        assert_eq!(used == Some(Used::Bucket(Effect::Creature)), captured, "{block:?} at {near_x}: {used:?}");
        assert_eq!(e.mobs.is_empty(), captured);
    }
}

/// v1.11: under a dedicated server's spawn protection (`spare_block`), the
/// cow in front of the protected block is still fed (`handleInteract` has
/// no spawn check), but a click the cow doesn't take stops there instead of
/// opening the block behind it.
#[test]
fn spare_block_uses_only_the_entity_in_front() {
    use voxelcraft::entity::MobKind;
    let used = |item: Item, spare_block: bool| {
        let (mut w, mut s, mut e) = scene(Some(item));
        w.set_block(WALL, Block::CRAFTING_TABLE);
        e.spawn(MobKind::Cow, DVec3::new(6.5, 145.5, 4.5));
        s.use_held(0, &mut w, &mut e, &UseContext { sneaking: false, others: &[], spare_block })
            .ok()
            .flatten()
            .map(|u| u.used)
    };
    let stone = Item::from_block(Block::STONE);
    assert_eq!(used(stone, false), Some(Used::Screen { cell: WALL, block: Block::CRAFTING_TABLE }));
    assert_eq!(used(stone, true), None);
    assert_eq!(used(Item::WHEAT, true), Some(Used::Animal));
    // A minecart the cow doesn't take isn't set on the rail behind it.
    let cart = |spare_block: bool| {
        let (mut w, mut s, mut e) = scene(Some(Item::MINECART));
        let rail = IVec3::new(6, 145, 4);
        w.set_block(rail - IVec3::Y, Block::STONE);
        w.set_block(rail, Block::RAIL);
        e.spawn(MobKind::Cow, DVec3::new(5.6, 145.0, 4.5));
        let aim = DVec3::new(6.5, 145.03, 4.5) - s.player.eye();
        (s.player.yaw, s.player.pitch) = (aim.z.atan2(aim.x) as f32, aim.y.atan2(aim.x.hypot(aim.z)) as f32);
        let used = s.use_held(0, &mut w, &mut e, &UseContext { sneaking: false, others: &[], spare_block });
        (used.unwrap().map(|u| u.used), e.minecarts.len())
    };
    assert_eq!(cart(false), (Some(Used::CartPlaced), 1));
    assert_eq!(cart(true), (None, 0));
}

/// The CLI's `draw [ticks]` holds use through fixed ticks: a bow shoots at the
/// requested draw, a crossbow loads after 25 ticks, and a charged crossbow fires
/// at once, all through the shared session.
#[test]
fn the_cli_draw_command_shoots_bows_loads_crossbows_and_fires_charged_ones() {
    use voxelcraft::agent::{Agent, Command, Event};
    use voxelcraft::session::ranged::{Ranged, power};
    let run = |agent: &mut Agent, w: &mut World, e: &mut Entities, ticks: u32| {
        for _ in 0..ticks {
            agent.tick(w, e);
        }
    };
    let (mut w, s, mut e) = scene(Some(Item::BOW));
    let mut agent = Agent::new(s.player.pos);
    agent.session.player.on_ground = true;
    agent.session.inventory.slots[0] = Some(Stack::new(Item::BOW, 1));
    agent.session.inventory.slots[1] = Some(Stack::new(Item::ARROW, 3));
    agent.execute(Command::Draw(12), &mut w, &mut e, &[]).unwrap();
    run(&mut agent, &mut w, &mut e, 12);
    let shot = agent.events.iter().find_map(|ev| match ev {
        Event::Shot(shot) => match shot.ranged {
            Ranged::ArrowShot { power, .. } => Some(power),
            _ => None,
        },
        _ => None,
    });
    assert_eq!(shot, Some(power(12)), "events: {:?}", agent.events);
    assert_eq!(e.arrows.len(), 1);
    assert_eq!(agent.session.inventory.get(1).unwrap().count, 2);
    assert_eq!(agent.session.inventory.get(0).unwrap().damage, 1);
    // No more shots after the requested ticks.
    run(&mut agent, &mut w, &mut e, 30);
    assert_eq!(e.arrows.len(), 1);

    // A crossbow loads once and fires on the next command.
    agent.events.clear();
    agent.session.inventory.slots[0] = Some(Stack::new(Item::CROSSBOW, 1));
    agent.execute(Command::Draw(25), &mut w, &mut e, &[]).unwrap();
    run(&mut agent, &mut w, &mut e, 25);
    assert_eq!(agent.session.inventory.get(0).unwrap().item, Item::CHARGED_CROSSBOW);
    assert_eq!(agent.session.inventory.get(1).unwrap().count, 1, "loading spends one arrow");
    assert!(
        agent.events.iter().any(|ev| matches!(ev, Event::Shot(s) if matches!(s.ranged, Ranged::CrossbowLoaded { .. })))
    );
    agent.execute(Command::Draw(1), &mut w, &mut e, &[]).unwrap();
    assert_eq!(agent.session.inventory.get(0).unwrap().item, Item::CROSSBOW);
    assert_eq!(e.arrows.len(), 2);

    // A short crossbow draw just lowers it, and a bow needs an arrow.
    run(&mut agent, &mut w, &mut e, 6);
    agent.execute(Command::Draw(10), &mut w, &mut e, &[]).unwrap();
    run(&mut agent, &mut w, &mut e, 10);
    assert_eq!(agent.session.inventory.get(0).unwrap().item, Item::CROSSBOW);
    assert_eq!(agent.session.inventory.get(1).unwrap().count, 1);
    agent.session.inventory.slots[1] = None;
    assert!(agent.execute(Command::Draw(5), &mut w, &mut e, &[]).is_err());
    agent.session.inventory.slots[0] = Some(Stack::new(Item::STICK, 1));
    assert!(agent.execute(Command::Draw(5), &mut w, &mut e, &[]).is_err());
}

/// Quick Charge shortens loading, Multishot looses three arrows (only the first
/// recoverable) and every arrow wears the crossbow (`ProjectileWeaponItem.shoot`).
#[test]
fn crossbow_enchantments_change_loading_volley_wear_and_pickup() {
    use voxelcraft::enchant::{Enchantment, Enchants};
    use voxelcraft::session::ranged::{Ranged, crossbow_charge_ticks};
    let enchanted = |quick: u8, multi: u8, pierce: u8| Stack {
        enchants: Enchants::NONE
            .with(Enchantment::QuickCharge, quick)
            .with(Enchantment::Multishot, multi)
            .with(Enchantment::Piercing, pierce),
        ..Stack::new(Item::CROSSBOW, 1)
    };
    // Quick Charge III loads in ten ticks and keeps its enchantments on the charged item.
    let (w, mut s, mut e) = scene(None);
    s.inventory.slots[0] = Some(enchanted(3, 1, 0));
    s.inventory.slots[1] = Some(Stack::new(Item::ARROW, 4));
    assert_eq!(crossbow_charge_ticks(s.inventory.get(0).unwrap().enchants), 10);
    s.start_draw(0, &w, &mut e).unwrap();
    for _ in 0..9 {
        let charging = s.tick_draw(0, true, &w, &mut e);
        assert!(charging.is_none_or(|c| matches!(c.ranged, Ranged::CrossbowCharging { .. })), "{charging:?}");
    }
    assert!(matches!(s.tick_draw(0, true, &w, &mut e).unwrap().ranged, Ranged::CrossbowLoaded { .. }));
    assert_eq!(s.inventory.get(0).unwrap().item, Item::CHARGED_CROSSBOW);
    assert_eq!(s.inventory.get(1).unwrap().count, 3, "multishot still spends one arrow");
    // Firing looses three arrows, one recoverable, and wears the crossbow three times.
    let shot = s.start_draw(0, &w, &mut e).unwrap();
    assert!(matches!(shot.ranged, Ranged::CrossbowFired { .. }));
    assert_eq!(e.arrows.len(), 3);
    assert_eq!(e.arrows.iter().filter(|a| a.pickup).count(), 1);
    assert_eq!(s.inventory.get(0).unwrap().damage, 3);
    assert_eq!(s.inventory.get(0).unwrap().item, Item::CROSSBOW);

    // Without Multishot: one arrow, one wear, and no Quick Charge means 25 ticks.
    let (w, mut s, mut e) = scene(None);
    s.inventory.slots[0] = Some(enchanted(0, 0, 2));
    s.inventory.slots[1] = Some(Stack::new(Item::ARROW, 2));
    s.start_draw(0, &w, &mut e).unwrap();
    for _ in 0..24 {
        let charging = s.tick_draw(0, true, &w, &mut e);
        assert!(charging.is_none_or(|c| matches!(c.ranged, Ranged::CrossbowCharging { .. })), "{charging:?}");
    }
    assert!(s.tick_draw(0, true, &w, &mut e).is_some());
    s.start_draw(0, &w, &mut e).unwrap();
    assert_eq!((e.arrows.len(), s.inventory.get(0).unwrap().damage), (1, 1));
    assert!(e.arrows[0].pickup && e.arrows[0].enchants.level(Enchantment::Piercing) == 2);

    // A nearly broken multishot crossbow stops after the arrow that breaks it.
    let (w, mut s, mut e) = scene(None);
    s.inventory.slots[0] = Some(Stack {
        item: Item::CHARGED_CROSSBOW,
        damage: Item::CROSSBOW.durability().unwrap() - 1,
        ..enchanted(0, 1, 0)
    });
    let shot = s.start_draw(0, &w, &mut e).unwrap();
    assert_eq!(shot.tool_broken, Some(Item::CROSSBOW));
    assert_eq!(e.arrows.len(), 1, "the break ends the volley");
}

#[test]
fn pick_block_reports_the_hotbar_slot_without_changing_anything() {
    let (w, mut s, _) = scene(None);
    s.inventory.slots[4] = Some(Stack::new(Item::from_block(Block::STONE), 7));
    let before = s.inventory.clone();
    assert_eq!(s.pick_hotbar_slot(0, &w), Some(4), "the wall is stone");
    assert_eq!(s.pick_hotbar_slot(9, &w), None, "invalid selected slot");
    assert_eq!(s.inventory.slots, before.slots, "read-only");
    s.inventory.slots.swap(4, 9);
    assert_eq!(s.pick_hotbar_slot(0, &w), None, "not in the hotbar");
}

#[test]
fn pick_block_cannot_swap_inventory_stacks_while_asleep_or_dead() {
    let (w, mut s, _) = scene(Some(Item::STICK));
    s.inventory.slots[12] = Some(Stack::new(Block::STONE, 7));
    let before = s.inventory.clone();
    s.sleeping = Some(0.);
    assert_eq!(s.pick_block(0, &w), None);
    s.sleeping = None;
    s.vitals.damage(100., "test", false);
    assert!(s.vitals.is_dead());
    assert_eq!(s.pick_block(0, &w), None);
    assert_eq!(s.inventory, before);
}

/// v1.1 Track 4 (FOO-02): `ShearsItem.useOn`: shears set a weeping or
/// twisting vine's tip to `GrowingPlantHeadBlock.MAX_AGE` (25), which never
/// grows again, for one point of wear; a tip already at 25 and the vine's
/// body aren't a shears use.
#[test]
fn shears_stop_a_vine_tip_growing() {
    use voxelcraft::world::nether_biome_blocks::{VINE_MAX_AGE, Vine};
    for vine in Vine::ALL {
        let (mut w, mut s, mut e) = scene(Some(Item::SHEARS));
        // What it hangs from or stands on.
        w.set_block(WALL - vine.grows(), Block::NETHERRACK);
        w.set_block(WALL, vine.head(3));
        assert_eq!(w.get_block(WALL), Some(vine.head(3)));
        let hit = s.block_hit(&w).map(|h| h.cell);
        assert_eq!(hit, Some(WALL), "the tip is under the crosshair");
        assert_eq!(use_held(&mut s, &mut w, &mut e, false), Some(Used::Cropped { cell: WALL }));
        assert_eq!(w.get_block(WALL), Some(vine.head(VINE_MAX_AGE)));
        assert_eq!(s.inventory.get(0).unwrap().damage, 1);
        let again = |s: &mut PlayerSession, w: &mut World, e: &mut Entities| {
            s.use_held(0, w, e, &UseContext { sneaking: false, others: &[], spare_block: false })
                .ok()
                .flatten()
                .map(|u| u.used)
        };
        assert_ne!(again(&mut s, &mut w, &mut e), Some(Used::Cropped { cell: WALL }), "already grown");
        assert_eq!(s.inventory.get(0).unwrap().damage, 1);
        // A body (with a tip beyond it, or it would become a tip itself).
        w.set_block(WALL + vine.grows(), vine.head(3));
        w.set_block(WALL, vine.plant());
        assert_ne!(again(&mut s, &mut w, &mut e), Some(Used::Cropped { cell: WALL }), "the body");
        assert_eq!(w.get_block(WALL), Some(vine.plant()));
    }
}

/// v1.2 Track 8 (FOO-02): `ShearsItem.useOn` on a cave vine tip below age
/// 25 sets it to 25, keeping its berries, for one point of wear; the tip
/// at 25 and the body aren't a shears use. A tip at 25 never random-ticks.
#[test]
fn shears_stop_a_cave_vine_tip_growing() {
    use voxelcraft::world::plant_ages::{Head, MAX_AGE, ticks};
    for berries in [false, true] {
        let kind = Head::CaveVines { berries };
        let (mut w, mut s, mut e) = scene(Some(Item::SHEARS));
        w.set_block(WALL + IVec3::Y, Block::STONE);
        w.set_block(WALL, kind.at(4));
        assert_eq!(w.get_block(WALL), Some(kind.at(4)));
        assert_eq!(s.block_hit(&w).map(|h| h.cell), Some(WALL), "the tip is under the crosshair");
        // With berries, the use picks them first (`CaveVines.use` as
        // `useWithoutItem`), keeping the tip's age.
        let kind = if berries {
            assert_eq!(use_held(&mut s, &mut w, &mut e, false), Some(Used::Harvested { cell: WALL }));
            assert_eq!(w.get_block(WALL), Some(Head::CaveVines { berries: false }.at(4)));
            Head::CaveVines { berries: false }
        } else {
            kind
        };
        assert_eq!(use_held(&mut s, &mut w, &mut e, false), Some(Used::Cropped { cell: WALL }));
        assert_eq!(w.get_block(WALL), Some(kind.at(MAX_AGE)));
        assert!(!ticks(kind.at(MAX_AGE)));
        assert_eq!(s.inventory.get(0).unwrap().damage, 1);
        let again = |s: &mut PlayerSession, w: &mut World, e: &mut Entities| {
            s.use_held(0, w, e, &UseContext { sneaking: false, others: &[], spare_block: false })
                .ok()
                .flatten()
                .map(|u| u.used)
        };
        assert_ne!(again(&mut s, &mut w, &mut e), Some(Used::Cropped { cell: WALL }), "already grown");
        assert_eq!(s.inventory.get(0).unwrap().damage, 1);
        // A body, with its tip below it.
        w.set_block(WALL - IVec3::Y, kind.at(3));
        w.set_block(WALL, kind.body());
        assert_eq!(w.get_block(WALL), Some(kind.body()));
        assert_ne!(again(&mut s, &mut w, &mut e), Some(Used::Cropped { cell: WALL }), "the body");
        assert_eq!(w.get_block(WALL), Some(kind.body()));
    }
}

#[test]
fn offhand_bottles_at_a_cauldron_or_hive_can_use_the_last_empty_slot() {
    use voxelcraft::{
        potion::Potion,
        world::{
            bees,
            block::Facing,
            utilities::{Contents, cauldron},
        },
    };

    let water = Item::potion(Potion::WATER);
    for (block, result) in
        [(cauldron(Contents::Water(2)), water), (bees::block(false, Facing::South, 5), Item::HONEY_BOTTLE)]
    {
        for mode in [GameMode::Survival, GameMode::Creative] {
            let (mut w, mut s, mut e) = scene(None);
            w.set_block(WALL, block);
            s.set_mode(mode);
            s.inventory.slots[1..].fill(Some(Stack::new(Item::STICK, 64)));
            s.inventory.offhand = Some(Stack::new(Item::GLASS_BOTTLE, 2));
            let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
            assert!(s.use_held(0, &mut w, &mut e, &ctx).unwrap().unwrap().off_hand);
            assert_eq!(s.inventory.get(0), Some(Stack::new(result, 1)));
            let left = if mode.is_creative() && result == water { 2 } else { 1 };
            assert_eq!(s.inventory.offhand, Some(Stack::new(Item::GLASS_BOTTLE, left)));
            assert!(e.items.is_empty());
        }
    }
}

/// v1.9 Track 6: Java 26.4's `PotionItem.useOn`. Water (drinkable, splash or
/// lingering) used on dirt makes mud; only the drinkable potion's
/// `use_remainder` leaves a glass bottle, in the slot when it was the last
/// one and in the inventory otherwise. Creative keeps the potion.
#[test]
fn water_bottles_make_mud_and_only_the_drinkable_one_leaves_a_bottle() {
    use voxelcraft::{potion::Potion, world::overworld_blocks::MUD};
    let floor = IVec3::new(4, 144, 4);
    let aimed = |stack: Stack, mode: GameMode| {
        let (mut w, mut s, mut e) = scene(None);
        s.inventory.slots[0] = Some(stack);
        s.set_mode(mode);
        w.set_block(floor, Block::DIRT);
        s.player.pitch = -1.5;
        let used = use_held(&mut s, &mut w, &mut e, false);
        (w, s, used)
    };
    let water = Item::potion(Potion::WATER);
    for (stack, left) in [
        (Stack::new(water, 1), Some(Item::GLASS_BOTTLE)),
        (Stack::new(Item::splash_potion(Potion::WATER), 1), None),
        (Stack::lingering_potion(Potion::WATER), None),
    ] {
        let (w, s, used) = aimed(stack, GameMode::Survival);
        assert_eq!(used, Some(Used::Mudded { cell: floor }), "{stack:?}");
        assert_eq!(w.get_block(floor), Some(MUD));
        assert_eq!(s.inventory.get(0).map(|s| s.item), left, "{stack:?}");
    }
    // Two stacked bottles: one is used, the bottle goes elsewhere.
    let (_, s, used) = aimed(Stack::new(water, 2), GameMode::Survival);
    assert_eq!(used, Some(Used::Mudded { cell: floor }));
    assert_eq!(s.inventory.get(0), Some(Stack::new(water, 1)));
    assert_eq!(s.inventory.find(Item::GLASS_BOTTLE).map(|i| s.inventory.get(i).unwrap().count), Some(1));
    // Creative uses nothing up and leaves no bottle.
    let (w, s, _) = aimed(Stack::new(water, 1), GameMode::Creative);
    assert_eq!(w.get_block(floor), Some(MUD));
    assert_eq!(s.inventory.get(0), Some(Stack::new(water, 1)));
    assert_eq!(s.inventory.find(Item::GLASS_BOTTLE), None);
    // Another potion, or a block outside `#convertible_to_mud`, does nothing.
    let (w, _, used) = aimed(Stack::new(Item::splash_potion(Potion::AWKWARD), 1), GameMode::Survival);
    assert!(!matches!(used, Some(Used::Mudded { .. })));
    assert_eq!(w.get_block(floor), Some(Block::DIRT));
    let (mut w, ..) = scene(None);
    w.set_block(floor, Block::DIRT);
    assert!(!w.water_potion_onto(floor, IVec3::NEG_Y), "not from below");
    assert!(!w.water_potion_onto(IVec3::new(4, 145, 4), IVec3::Y), "not on air");
    assert!(w.water_potion_onto(floor, IVec3::X));
}

/// v1.9 Track 6: Java 26.4's `Player.interactOn` passes while the held item
/// is cooling down: an ender pearl on cooldown no longer rides a saddled pig.
#[test]
fn a_held_item_cooling_down_skips_entity_interaction() {
    use voxelcraft::entity::MobKind;
    for (cooling, rides) in [(false, true), (true, false)] {
        let (mut w, mut s, mut e) = scene(Some(Item::ENDER_PEARL));
        w.set_block(WALL, Block::AIR);
        e.spawn(MobKind::Pig, DVec3::new(6.5, 145.0, 4.5));
        e.mobs[0].mount.as_mut().unwrap().slots[0] = Some(Stack::new(Item::SADDLE, 1));
        s.player.pitch = -0.5;
        if cooling {
            s.vitals.pearl_cooldown = 0.5;
        }
        assert_eq!(s.item_cooling_down(0), cooling);
        let used = s
            .use_held(0, &mut w, &mut e, &UseContext { sneaking: false, others: &[], spare_block: false })
            .ok()
            .flatten()
            .map(|u| u.used);
        assert_eq!(matches!(used, Some(Used::Mounted(_))), rides, "cooling {cooling}: {used:?}");
        assert_eq!(e.mount_for_player(PlayerId(6)).is_some(), rides);
    }
}
