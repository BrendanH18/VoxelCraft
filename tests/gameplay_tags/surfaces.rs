use super::*;

#[test]
fn above_air_predicates_control_tools_and_frost_walker_without_changing_collision() {
    with_tags("air", &[("block/air", &["torch", "glass"])], |pack| {
        let p = IVec3::new(5, 4, 5);
        let mut e = Entities::new(6);
        for (tool, result) in [(ToolKind::Hoe, Block::FARMLAND), (ToolKind::Shovel, Block::DIRT_PATH)] {
            for (above, applies) in [(Block::AIR, !pack), (Block::TORCH, pack)] {
                let mut w = world();
                w.set_block(p, Block::DIRT);
                w.set_block(p + IVec3::Y, above);
                let mut actor = holding(Item::tool(tool, Tier::Iron), 1);
                // From the side the torch never intercepts the use.
                actor.player.pos = DVec3::new(3., 3., 5.5);
                let used = actor.use_held(0, &mut w, &mut e, &USE);
                if applies {
                    assert!(matches!(used.unwrap().unwrap().used, Used::Tilled { .. } | Used::Path { .. }));
                } else {
                    assert_eq!(used.unwrap_err(), "selected item cannot be placed");
                }
                assert_eq!(w.get_block(p), Some(if applies { result } else { Block::DIRT }));
                assert_eq!(actor.inventory.get(0).unwrap().damage, u16::from(applies));
            }
        }

        let mut w = world();
        for q in [p, p + IVec3::X] {
            w.set_block(q, Block::WATER);
        }
        w.set_block(p + IVec3::Y, Block::GLASS);
        let feet = p.as_dvec3() + DVec3::new(0.5, 1., 0.5);
        assert_eq!(w.frost_walk(feet, 1, |_| false), 1);
        assert_eq!(w.get_block(p) != Some(Block::WATER), pack);
        assert_eq!(w.get_block(p + IVec3::X) != Some(Block::WATER), !pack);
        assert!(voxelcraft::physics::overlaps_solid(&w, feet, voxelcraft::player::SHAPE));
    });
}

#[test]
fn the_surface_above_controls_the_snowy_state() {
    use voxelcraft::world::{overworld_blocks as ob, snowy};
    with_tags("snow", &[("block/snow", &["glass"])], |pack| {
        let p = IVec3::new(5, 4, 5);
        let mut w = world();
        for ground in [Block::GRASS, ob::PODZOL, ob::MYCELIUM] {
            w.set_block(p, ground);
            for (cover, snow) in [(Block::SNOW, !pack), (Block::GLASS, pack), (Block::AIR, false)] {
                w.set_block(p + IVec3::Y, cover);
                assert_eq!(w.get_block(p).and_then(snowy::snowy_of), Some((ground, snow)));
            }
        }
    });
}

#[test]
fn cart_placement_dispensing_and_tnt_protection_allow_new_members_but_travel_needs_tracks() {
    use voxelcraft::entity::minecart::rail_cell;
    use voxelcraft::world::rails::POWERED_RAIL;
    with_tags("rails", &[("block/rails", &["torch", "powered_rail"])], |pack| {
        let p = IVec3::new(7, 1, 7);
        let center = p.as_dvec3() + DVec3::splat(0.5);
        for (base, cart, travel) in
            [(Block::TORCH, pack, false), (Block::RAIL, !pack, !pack), (POWERED_RAIL, true, true)]
        {
            let mut w = world();
            assert!(w.set_block(p - IVec3::Y, Block::DIRT));
            assert!(w.set_block(p, base));
            let mut actor = holding(Item::MINECART, 1);
            actor.player.pos = DVec3::new(7.5, 2., 7.5);
            actor.player.pitch = -std::f32::consts::FRAC_PI_2;
            let used = actor.use_held(0, &mut w, &mut Entities::new(5), &USE);
            assert_eq!(used.is_ok_and(|u| u.is_some_and(|u| matches!(u.used, Used::CartPlaced))), cart, "{base:?}");
            assert_eq!(actor.inventory.get(0).is_none(), cart);
            assert_eq!(w.dispensed_cart_pos(p - IVec3::X, IVec3::X).is_some(), cart);
            assert_eq!(w.dispensed_cart_pos(p - IVec3::X + IVec3::Y, IVec3::X).is_some(), cart);
            assert_eq!(rail_cell(&w, center).is_some(), travel);
            assert_eq!(rail_cell(&w, center + DVec3::Y).is_some(), travel);
            let blasted = w.rail_sparing_exploded_cells(center, 4.);
            assert_eq!(blasted.contains(&p), !cart);
            assert_eq!(blasted.contains(&(p - IVec3::Y)), !cart);
        }
    });
}

#[test]
fn igniters_smoke_splash_water_and_hand_dousing_obey_different_rules() {
    use voxelcraft::world::{colour_blocks::candle, utilities as u};
    with_tags(
        "fire",
        &[
            ("block/campfires", &["candle", "furnace"]),
            ("block/candles", &["soul_campfire"]),
            ("block/candle_cakes", &["white_candle"]),
            ("item/douses_campfires", &["iron_sword", "snowball"]),
        ],
        |pack| {
            let p = IVec3::new(7, 1, 7);
            let mut w = world();
            let mut e = Entities::new(5);
            let aiming = |item| {
                let mut actor = holding(item, 1);
                actor.player.pos = DVec3::new(7.5, 2., 7.5);
                actor.player.pitch = -std::f32::consts::FRAC_PI_2;
                actor
            };
            let fire = |b, lit| u::campfire(u::Campfire { lit, ..u::campfire_of(b).unwrap() });
            for (unlit, lit, lightable, smoke) in [
                (fire(u::CAMPFIRE, false), u::CAMPFIRE, !pack, !pack),
                (fire(u::SOUL_CAMPFIRE, false), u::SOUL_CAMPFIRE, true, !pack),
                (candle::candle(0, 1, false, false), candle::candle(0, 1, true, false), true, pack),
                (candle::candle(1, 1, false, false), candle::candle(1, 1, true, false), true, false),
                (candle::candle(2, 1, false, false), candle::candle(2, 1, true, false), !pack, false),
                (candle::cake(0, false), candle::cake(0, true), !pack, false),
            ] {
                w.set_block(p + IVec3::Y, Block::AIR);
                w.set_block(p, unlit);
                assert!(!w.hive_smoked(p + IVec3::Y * 3));
                let mut actor = aiming(Item::FIRE_CHARGE);
                let _ = actor.use_held(0, &mut w, &mut e, &USE);
                assert_eq!(w.get_block(p), Some(if lightable { lit } else { unlit }), "{unlit:?}");
                w.set_block(p + IVec3::Y, Block::AIR);
                w.set_block(p, lit);
                assert_eq!(w.hive_smoked(p + IVec3::Y * 3), smoke, "{lit:?}");
                assert_eq!(w.dowse_fire(p, None).is_some(), lightable);
                if !lightable && candle::is_lit(lit) {
                    // Removing a candle from the ignition tag does not
                    // prevent empty-hand use of the candle itself.
                    assert!(w.extinguish_candle(p));
                }
            }
            for (b, smoke) in [(Block::FURNACE, false), (Block::LIT_FURNACE, pack)] {
                w.set_block(p, b);
                w.set_block(p + IVec3::Y, Block::STONE);
                assert_eq!(w.hive_smoked(p + IVec3::Y * 2), smoke);
            }
            w.set_block(p + IVec3::Y, Block::AIR);
            for (tool, douse) in [(ToolKind::Sword, pack), (ToolKind::Shovel, !pack)] {
                w.set_block(p, u::CAMPFIRE);
                let mut actor = aiming(Item::tool(tool, Tier::Iron));
                let _ = actor.use_held(0, &mut w, &mut e, &USE);
                assert_eq!(w.get_block(p), Some(fire(u::CAMPFIRE, !douse)));
                assert_eq!(actor.inventory.get(0).unwrap().damage, u16::from(douse));
            }
            w.set_block(p, u::CAMPFIRE);
            let mut actor = aiming(Item::SNOWBALL);
            let used = actor.use_held(0, &mut w, &mut e, &USE).unwrap().unwrap();
            assert_eq!(matches!(used.used, Used::Utility { .. }), pack);
            assert_eq!(actor.inventory.get(0).is_some(), pack);
        },
    );
}

#[test]
fn a_player_is_pushed_out_only_by_suffocating_collision() {
    use voxelcraft::player::{MoveInput, Player};
    with_tags("suffocation", &[("block/causes_suffocation", &["dirt", "torch"])], |pack| {
        let p = IVec3::new(4, 1, 4);
        let mut w = world();
        for (b, pushes) in [(Block::STONE, !pack), (Block::DIRT, true), (Block::TORCH, false)] {
            w.set_block(p, b);
            let start = DVec3::new(4.12, 1., 4.5);
            let mut player = Player::new(start);
            player.tick(MoveInput::default(), &w);
            assert_eq!((player.pos - start).with_y(0.).length() > 0.05, pushes, "{b:?} {:?}", player.pos);
        }
    });
}

#[test]
fn adults_claim_sleeping_places_independently_of_babies_jumping() {
    use voxelcraft::color::DyeColor;
    with_tags(
        "sleep",
        &[
            ("block/villagers_can_sleep_on_bed", &["blue_bed", "stone"]),
            ("block/villager_babies_can_jump_on_bed", &["red_bed"]),
        ],
        |pack| {
            for (color, sleep, jump) in [(DyeColor::Red, !pack, true), (DyeColor::Blue, true, !pack)] {
                let mut w = world();
                let p = IVec3::new(8, 1, 8);
                let pos = p.as_dvec3() + DVec3::new(0.5, 0.5625, 0.5);
                w.set_block(p - IVec3::X, Block::colored_bed(color, false));
                w.set_block(p, Block::colored_bed(color, true));
                let mut adult = Entities::new(1);
                adult.spawn(K::Villager, pos);
                adult.village_time = 0.6;
                let mut slept = false;
                for _ in 0..180 {
                    adult.update(0.05, &w, &ctx());
                    let v = adult.mobs[0].villager.as_ref().unwrap();
                    slept |= v.sleeping;
                }
                let v = adult.mobs[0].villager.as_ref().unwrap();
                assert_eq!(v.home, sleep.then_some(p), "claim {color:?}");
                assert_eq!(slept, sleep, "rest {color:?}");

                // Off the spot a sleeper lies on: a villager awake there gets
                // up beside its bed.
                let pos = pos + DVec3::X * 0.1;
                let mut baby = Entities::new(1);
                baby.spawn(K::Villager, pos);
                baby.village_time = 0.18;
                baby.mobs[0].baby = true;
                baby.mobs[0].age = -24000;
                let mut jumped = false;
                let c = ctx();
                for _ in 0..800 {
                    // Keep the baby on the mattress through the random play
                    // options. A walk back up from the floor is not a bed jump.
                    let m = &mut baby.mobs[0];
                    m.pos = pos;
                    m.on_ground = true;
                    m.vel = DVec3::ZERO;
                    baby.update(0.05, &w, &c);
                    if baby.mobs[0].vel.y > 0.2 {
                        jumped = true;
                        break;
                    }
                }
                assert_eq!(jumped, jump, "play {color:?}");
            }
        },
    );
}

#[test]
fn a_dolphin_can_swim_but_not_leap_from_tagged_water() {
    use voxelcraft::{entity::MobWorld, physics::BlockSource};
    struct Sea;
    impl BlockSource for Sea {
        fn block(&self, p: IVec3) -> Option<Block> {
            Some(match p.y.cmp(&1) {
                std::cmp::Ordering::Less => Block::STONE,
                std::cmp::Ordering::Equal => Block::WATER,
                std::cmp::Ordering::Greater => Block::AIR,
            })
        }
    }
    impl MobWorld for Sea {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, _: i32, _: i32) -> Option<i32> {
            Some(1)
        }
        fn exposed(&self, p: IVec3) -> bool {
            p.y > 1
        }
    }
    with_tags("dolphin", &[("block/blocks_dolphin_jump", &["water"])], |pack| {
        let mut e = Entities::new(11);
        let pos = DVec3::new(0.5, 1., 0.5);
        e.spawn(K::Dolphin, pos);
        e.mobs[0].persistent = true;
        let mut c = ctx();
        c.players.clear();
        let mut top: f64 = 0.;
        for _ in 0..1200 {
            e.update(0.05, &Sea, &c);
            top = top.max(e.mobs[0].pos.y);
        }
        assert!(e.mobs[0].pos.distance(pos) > 0.5);
        assert_eq!(top > 2.5, !pack, "height {top}");
    });
}

#[test]
fn shulker_box_exceptions_alter_connections_and_fence_collision() {
    use voxelcraft::world::{block::Facing, shape, shulker_box};
    with_tags("connections", &[("block/shulker_boxes", &["stone"])], |pack| {
        let side = Facing::East;
        for (neighbor, join) in
            [(Block::STONE, !pack), (shulker_box::item_state(None), pack), (Block::DIRT, true), (Block::PUMPKIN, false)]
        {
            assert_eq!(shape::fence_connects(Block::OAK_FENCE, neighbor, side), join, "{neighbor:?}");
            assert_eq!(shape::pane_connects_on(neighbor, side), join);
            assert_eq!(shape::wall_connects(neighbor, side), join);
            let collision =
                shape::collision(Block::OAK_FENCE, |f| if f == side { neighbor } else { Block::AIR }, Block::AIR);
            assert_eq!(collision.as_slice().iter().any(|b| b.max[0] == 16), join);
        }
    });
}

#[test]
fn anvil_transactions_follow_the_live_tag_for_menus_and_commands() {
    use voxelcraft::{
        agent::{Agent, Command},
        session::workstations::{Take, Workstation},
    };
    with_tags("anvil-use", &[("block/anvil", &["stone", "chipped_anvil"])], |pack| {
        let mut w = world();
        let mut e = Entities::new(7);
        let p = IVec3::new(3, 2, 2);
        w.set_block(p - IVec3::Y, Block::STONE);
        let mut a = Agent::new(DVec3::new(0.5, 1., 2.5));
        let item = Some(Stack::new(Item::DIAMOND, 1));
        a.vitals.xp.add_levels(2);
        a.inventory.slots[0] = item;
        w.set_block(p, Block::ANVIL);
        let command = a.execute(Command::AnvilName("Held".into()), &mut w, &mut e, &[]);
        assert_eq!(command.is_ok(), !pack, "{command:?}");
        assert_eq!(a.inventory.get(0).unwrap().name.as_str(), (!pack).then_some("Held"));
        assert_eq!(a.vitals.xp.level, if pack { 2 } else { 1 });

        // The player opens a real anvil, then the block under the menu changes.
        w.set_block(p, Block::CHIPPED_ANVIL);
        let station = Workstation::Anvil(p);
        station.check(&a, &w).unwrap();
        a.set_work_input(0, item);
        assert!(a.set_anvil_name("Menu"));
        w.set_block(p, Block::STONE);
        let take = a.take_work_result(station, Take::Cursor, &mut w, &mut e);
        assert_eq!(take.is_ok(), pack, "{take:?}");
        assert_eq!(a.work[0], if pack { None } else { item });
        assert_eq!(a.inventory.cursor.as_ref().map(Stack::display_name), pack.then_some("Menu"));
        assert_eq!(a.vitals.xp.level, 1);
    });
}

#[test]
fn anvil_tags_control_menu_wear_and_fall_wear_separately_from_impact_damage() {
    use voxelcraft::enchant::{falling_anvil_landing, wear_anvil};
    with_tags("anvil", &[("block/anvil", &["stone", "chipped_anvil"])], |pack| {
        let mut w = world();
        let p = IVec3::new(2, 1, 2);
        for (block, wears) in
            [(Block::ANVIL, !pack), (Block::DAMAGED_ANVIL, !pack), (Block::CHIPPED_ANVIL, true), (Block::STONE, pack)]
        {
            w.set_block(p, block);
            let changed = (0..256).find_map(|_| wear_anvil(&mut w, p));
            assert_eq!(changed, wears.then(|| block.anvil_damaged().is_none()), "{block:?}");
            let expected = if wears { block.anvil_damaged().unwrap_or(Block::AIR) } else { block };
            assert_eq!(w.get_block(p), Some(expected));
            if block.is_anvil() {
                assert_eq!(falling_anvil_landing(block, 4., 0.), (6., wears.then(|| block.anvil_damaged())));
            }
        }
    });
}

#[test]
fn parrots_choose_a_log_perch_and_keep_real_leaves_as_an_independent_option() {
    with_tags("perch", &[("block/logs", &["dirt"])], |pack| {
        let mut w = world();
        let origin = IVec3::new(12, 1, 12);
        let left = origin - 3 * IVec3::X;
        let right = origin + 3 * IVec3::X;
        // A nearby player keeps the stroll goal active.
        let c = ctx();
        w.set_block(left, Block::LOG);
        w.set_block(right, Block::DIRT);
        let heads_right = |w: &World| {
            let mut e = Entities::new(90);
            e.spawn(K::Parrot, origin.as_dvec3() + DVec3::new(0.5, 0., 0.5));
            for _ in 0..4000 {
                e.update(0.05, w, &c);
                let x = e.mobs[0].pos.x;
                if (x - 12.5).abs() > 1.0 {
                    return x > 12.5;
                }
            }
            panic!("no flight toward either perch, ended at {:?}", e.mobs[0].pos);
        };
        assert_eq!(heads_right(&w), pack);
        w.set_block(left, Block::LEAVES);
        assert!(!heads_right(&w), "leaves first in scan order");
    });
}

#[test]
fn jungle_ocelots_spawn_on_tagged_ground() {
    use voxelcraft::{entity::MobWorld, physics::BlockSource, world::terrain::Biome};

    // Multiple well-lit spawning floors keep the category pack walk short.
    struct Jungle(Block);
    impl BlockSource for Jungle {
        fn block(&self, p: IVec3) -> Option<Block> {
            Some(if (64..=128).contains(&p.y) && p.y % 4 == 0 { self.0 } else { Block::AIR })
        }
    }
    impl MobWorld for Jungle {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, _: i32, _: i32) -> Option<i32> {
            Some(128)
        }
        fn exposed(&self, _: IVec3) -> bool {
            true
        }
        fn biome(&self, _: i32, _: i32) -> Biome {
            Biome::Jungle
        }
    }

    with_tags("ocelots", &[("block/leaves", &["stone"])], |pack| {
        let mut c = ctx();
        c.players[0].pos.y = 96.;
        c.spawning = true;
        for (ground, allowed) in [(Block::LEAVES, !pack), (Block::STONE, pack)] {
            let mut e = Entities::new(10);
            let jungle = Jungle(ground);
            let spawned = (0..40).any(|_| {
                e.update(0.05, &jungle, &c);
                e.mobs.iter().any(|m| m.kind == K::Ocelot)
            });
            assert_eq!(spawned, allowed, "ground {ground:?}");
        }
    });
}

#[test]
fn cats_can_sit_on_an_independently_tagged_bed_head() {
    use voxelcraft::color::DyeColor;
    with_tags(
        "sitting",
        &[("block/beds", &["blue_bed"]), ("block/cats_can_sit_on", &["red_bed", "blue_bed"])],
        |pack| {
            let mut c = ctx();
            c.players[0].pos = DVec3::new(10.5, 1.0, 3.5);
            for (color, can_sit) in [(DyeColor::Blue, false), (DyeColor::Red, pack)] {
                let mut w = world();
                // Only the bed head has space above it.
                let bed = IVec3::new(13, 1, 10);
                w.set_block(bed + IVec3::X, Block::colored_bed(color, false));
                w.set_block(bed, Block::colored_bed(color, true));
                w.set_block(bed + IVec3::X + IVec3::Y, Block::STONE);
                let mut e = Entities::new(21);
                e.spawn(K::Cat, DVec3::new(10.5, 1., 10.5));
                e.mobs[0].animal.as_mut().unwrap().owner = Some(PlayerId::HOST);
                let sat = (0..400).any(|_| {
                    e.update(0.05, &w, &c);
                    let cat = &e.mobs[0];
                    cat.animal.as_ref().unwrap().sit_pose && cat.pos.floor().as_ivec3() == bed
                });
                assert_eq!(sat, can_sit, "{color:?}");
            }
        },
    );
}

#[test]
fn dismount_and_spawning_keep_immunity_separate_from_collision_and_damage() {
    use voxelcraft::{
        entity::valid_empty_cell,
        world::{dismount::find_safe_dismount_location, overworld_blocks::SWEET_BERRY_BUSH, wither_rose::WITHER_ROSE},
    };
    with_tags(
        "danger",
        &[
            ("block/fire", &["torch"]),
            ("block/default_immune_to", &["sweet_berry_bush", "magma_block", "stone", "water"]),
            ("block/fox_immune_to", &["wither_rose"]),
            ("block/polar_bear_immune_to", &["wither_rose"]),
            ("block/snow_golem_immune_to", &["wither_rose"]),
            ("block/stray_immune_to", &["wither_rose"]),
            ("block/wither_immune_to", &["sweet_berry_bush"]),
            ("block/wither_skeleton_immune_to", &["sweet_berry_bush"]),
        ],
        |pack| {
            let mut w = world();
            let p = IVec3::new(7, 1, 7);
            w.set_block(p - IVec3::Y, Block::MAGMA);
            assert_eq!(find_safe_dismount_location(&w, p, true).is_some(), pack);
            w.set_block(p - IVec3::Y, Block::STONE);
            for (block, passes) in [(Block::TORCH, !pack), (Block::FIRE, pack)] {
                w.set_block(p, block);
                assert_eq!(find_safe_dismount_location(&w, p, true).is_some(), passes);
                assert!(find_safe_dismount_location(&w, p, false).is_some());
                assert_eq!(valid_empty_cell(block, K::Pig), passes);
                assert!(valid_empty_cell(block, K::Blaze), "fire resistance");
            }
            for kind in [K::Fox, K::PolarBear, K::SnowGolem, K::Stray] {
                assert_eq!(valid_empty_cell(WITHER_ROSE, kind), pack, "{kind:?}");
                assert!(!valid_empty_cell(SWEET_BERRY_BUSH, kind), "no inheritance from default");
            }
            for kind in [K::Wither, K::WitherSkeleton, K::Pig] {
                assert_eq!(valid_empty_cell(SWEET_BERRY_BUSH, kind), pack, "{kind:?}");
                assert!(!valid_empty_cell(WITHER_ROSE, kind));
            }
            for b in [Block::STONE, Block::WATER] {
                assert!(!valid_empty_cell(b, K::Pig), "{b:?}");
            }
        },
    );
}

#[test]
fn move_control_exempts_tagged_doors_and_fences_from_the_collision_jump() {
    use voxelcraft::entity::path::steer;
    with_tags("jump", &[("block/doors", &["stone"]), ("block/fences", &["dirt"])], |pack| {
        let mut w = world();
        let p = IVec3::new(8, 1, 8);
        let pos = p.as_dvec3() + DVec3::new(0.5, 0., 0.5);
        for (b, jump) in
            [(Block::OAK_DOOR, pack), (Block::OAK_FENCE, pack), (Block::STONE, !pack), (Block::DIRT, !pack)]
        {
            w.set_block(p, b);
            let (_, inside) = steer(&w, pos, 0., pos + DVec3::X, 0.6, 0.9).unwrap();
            assert_eq!(inside, jump, "{b:?}");
            let (_, ledge) = steer(&w, pos, 0., pos + DVec3::Y, 0.6, 0.9).unwrap();
            assert!(ledge);
        }
    });
}
