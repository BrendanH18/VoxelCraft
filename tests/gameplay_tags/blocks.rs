use super::*;
use voxelcraft::world::{
    bubble, cave_blocks as cb,
    chunk::ChunkData,
    gen5_blocks::{self as g, Potent},
    overworld_blocks as ob,
    sculk::SculkSound,
    vibration::{EventSource, GameEvent},
};

#[test]
fn catalyst_converts_the_substrate_under_a_death_according_to_the_spread_tag() {
    with_tags("catalyst", &[("block/sculk_replaceable", &["cobblestone"])], |pack| {
        let p = IVec3::new(12, 3, 12);
        for (block, converts) in [
            (ob::PODZOL, !pack),
            (ob::MYCELIUM, !pack),
            (ob::MUDDY_MANGROVE_ROOTS, !pack),
            (g::SULFUR, !pack),
            (g::CINNABAR, !pack),
            (Block::COBBLESTONE, pack),
            (g::POLISHED_SULFUR, false),
            (Block::COBBLED_DEEPSLATE, false),
        ] {
            let mut w = world();
            assert!(w.set_block(p, block));
            assert!(w.set_block(p + IVec3::X * 3, cb::SCULK_CATALYST));
            assert!(w.sculk_catalyst_death(p.as_dvec3() + DVec3::new(0.5, 1., 0.5), 1));
            w.tick_redstone();
            w.tick_sculk();
            assert_eq!(w.get_block(p), Some(if converts { cb::SCULK } else { block }), "{block:?}, pack {pack}");
        }
    });
}

#[test]
fn wool_shapes_dampen_events_at_the_source_only_unless_the_pack_changes_the_tag() {
    use voxelcraft::world::colour_blocks::{family_slab, family_stairs};
    with_tags("dampening", &[("block/dampens_vibrations", &["stone"])], |pack| {
        let p = IVec3::new(12, 4, 12);
        for (affected, silent) in [
            (family_stairs(4).with_water(true), !pack),
            (family_slab(15), !pack),
            (family_stairs(16), false),
            (Block::STONE, pack),
        ] {
            let mut w = world();
            assert!(w.set_block(p, cb::SCULK_SENSOR));
            assert!(w.set_block(p - IVec3::X * 2, family_stairs(0)));
            let source = p - IVec3::X * 4;
            assert!(w.set_block(source, affected));
            assert!(w.destroy_block(source, false));
            for _ in 0..6 {
                w.tick_redstone();
                w.tick_sculk();
            }
            assert_eq!(w.sculk_entity(p).unwrap().last_frequency, if silent { 0 } else { 12 }, "{affected:?}");
        }
    });
}

#[test]
fn allay_note_memory_respects_the_occlusion_tag() {
    use voxelcraft::{simulation::difficulty::Difficulty, world::gadgets::NOTE};
    with_tags("allay", &[("block/occludes_vibration_signals", &["stone"])], |pack| {
        let note = IVec3::new(8, 4, 8);
        for (wall, blocked) in [(Block::STONE, pack), (Block::WOOL, !pack)] {
            let mut w = world();
            assert!(w.set_block(note, NOTE));
            assert!(w.set_block(note + IVec3::X * 2, wall));
            let mut e = Entities::new(1);
            e.spawn(K::Allay, note.as_dvec3() + DVec3::new(4.5, 0., 0.5));
            assert!(w.strike_note(note));
            for _ in 0..6 {
                e.update_world(0.05, &mut w, &ctx(), Difficulty::Normal);
            }
            assert_eq!(e.mobs[0].allay.as_ref().unwrap().note, (!blocked).then_some(note), "{wall:?}, pack {pack}");
        }
    });
}

#[test]
fn vibrations_are_occluded_in_transit_and_re_emitted_at_the_tagged_neighbor() {
    with_tags(
        "vibrations",
        &[("block/occludes_vibration_signals", &["stone"]), ("block/vibration_resonators", &["dirt"])],
        |pack| {
            let source = EventSource::player(PlayerId(4), false);
            let center = |p: IVec3| p.as_dvec3() + DVec3::splat(0.5);
            let p = IVec3::new(12, 4, 12);
            for (wall, blocked) in [(Block::STONE, pack), (Block::WOOL, !pack)] {
                let mut w = world();
                assert!(w.set_block(p, cb::SCULK_SENSOR));
                assert!(w.set_block(p - IVec3::X * 2, wall));
                let from = center(p - IVec3::X * 4);
                assert_eq!(w.vibration_occluded(from, center(p)), blocked);
                w.emit_game_event(from, GameEvent::EntityDamage, source, None);
                for _ in 0..10 {
                    w.tick_redstone();
                    w.tick_sculk();
                }
                assert_eq!(w.sculk_entity(p).unwrap().last_frequency, if blocked { 0 } else { 7 });
            }

            let mut w = world();
            let far = p + IVec3::X * 8;
            w.set_block(p, cb::SCULK_SENSOR);
            w.set_block(p + IVec3::X, Block::DIRT);
            w.set_block(p - IVec3::X, ob::AMETHYST_BLOCK);
            w.set_block(far, cb::SCULK_SENSOR);
            w.emit_game_event(center(p - IVec3::X * 2), GameEvent::EntityDamage, source, None);
            for _ in 0..14 {
                w.tick_redstone();
                w.tick_sculk();
            }
            let sounds: Vec<_> = w
                .take_sculk_sounds()
                .into_iter()
                .filter_map(|(at, sound)| matches!(sound, SculkSound::Resonate(_)).then_some(at))
                .collect();
            assert_eq!(sounds, [center(if pack { p + IVec3::X } else { p - IVec3::X })]);
            assert_eq!(w.sculk_entity(far).unwrap().last_frequency, if pack { 7 } else { 0 });
        },
    );
}

#[test]
fn steps_choose_the_surface_muffled_ground_and_crystal_chime() {
    use voxelcraft::entity::mob_steps::{Footstep, PlayerStep, StepCue, camel_sand, footstep, player_step};
    with_tags(
        "sounds",
        &[
            ("block/camel_sand_step_sound_blocks", &["dirt"]),
            ("block/inside_step_sound_blocks", &["poppy", "dandelion"]),
            ("block/combination_step_sound_blocks", &["poppy"]),
            ("block/crystal_sound_blocks", &["dirt"]),
        ],
        |pack| {
            for (b, sand) in [(Block::DIRT, pack), (Block::SAND, !pack), (Block::RED_SAND, !pack)] {
                let step = |k| footstep(k, false, camel_sand(b), false);
                assert_eq!(step(K::Camel), Footstep::Own(if sand { StepCue::CamelSand } else { StepCue::Camel }));
                assert_eq!(
                    step(K::CamelHusk),
                    Footstep::Own(if sand { StepCue::CamelHuskSand } else { StepCue::CamelHusk })
                );
            }
            for (ground, crystal) in [(Block::DIRT, pack), (ob::AMETHYST_BLOCK, !pack)] {
                for (above, use_above, muffled_ground) in [
                    (Block::POPPY, pack, pack),
                    (Block::DANDELION, pack, false),
                    (ob::SNOW_LAYER, !pack, !pack),
                    (ob::LILY_PAD, !pack, false),
                ] {
                    let primary = if use_above { above } else { ground };
                    assert_eq!(player_step(ground, above), PlayerStep { primary, muffled_ground, crystal });
                }
            }
        },
    );
}

#[test]
fn egg_boost_persists_as_a_scheduled_tick_and_bees_only_advance_growable_crops() {
    use voxelcraft::world::sniffer_egg;
    with_tags(
        "crops",
        &[("block/sniffer_egg_hatch_boost", &["dirt"]), ("block/bee_growables", &["stone", "carrots"])],
        |pack| {
            let p = IVec3::new(10, 1, 10);
            for (base, boosted) in [(Block::DIRT, pack), (ob::MOSS_BLOCK, !pack)] {
                let mut w = world();
                w.set_block(p - IVec3::Y, base);
                assert!(w.set_block(p, sniffer_egg::EGG));
                let schedule = w.redstone_to_string();
                w.load_redstone(&schedule);
                let saved = w.redstone_to_string();
                let entry = saved.split('|').find(|s| s.starts_with("t,10,1,10,")).unwrap();
                let delay = entry.split(',').nth(4).unwrap().parse::<u64>().unwrap();
                assert!((if boosted { 4000..4300 } else { 8000..8300 }).contains(&delay));
            }
            let mut w = world();
            w.set_block(p - IVec3::Y, Block::FARMLAND);
            w.set_block(p, Block::wheat(1));
            assert_eq!(w.bee_grow_crop(p), !pack);
            assert_eq!(w.get_block(p), Some(Block::wheat(if pack { 1 } else { 2 })));
            w.set_block(p, Item::CARROT.places().unwrap());
            assert!(w.bee_grow_crop(p));
            w.set_block(p, Block::STONE);
            assert!(!w.bee_grow_crop(p));
            assert_eq!(w.get_block(p), Some(Block::STONE));
        },
    );
}

#[test]
fn bubble_columns_seed_propagate_and_collapse_when_the_base_changes() {
    with_tags(
        "columns",
        &[
            ("block/enables_bubble_column_push_up", &["stone", "dirt"]),
            ("block/enables_bubble_column_drag_down", &["dirt", "sand"]),
        ],
        |pack| {
            for (base, column) in [
                (Block::STONE, pack.then_some(bubble::UP)),
                (Block::DIRT, pack.then_some(bubble::UP)),
                (Block::SAND, pack.then_some(bubble::DOWN)),
                (Block::SOUL_SAND, (!pack).then_some(bubble::UP)),
                (Block::MAGMA, (!pack).then_some(bubble::DOWN)),
            ] {
                let p = IVec3::new(8, 2, 8);
                let mut chunk = ChunkData::Uniform(Block::AIR);
                chunk.set(8, 1, 8, base);
                chunk.set(8, 2, 8, Block::WATER);
                assert_eq!(bubble::seeds(&chunk, IVec3::ZERO), if column.is_some() { vec![p] } else { vec![] });
                let mut w = world();
                w.set_block(p - IVec3::Y, base);
                for y in 0..3 {
                    w.set_block(p + IVec3::Y * y, Block::WATER);
                }
                for _ in 0..20 {
                    w.tick_redstone();
                }
                assert_eq!(w.get_block(p + IVec3::Y * 2), Some(column.unwrap_or(Block::WATER)), "{base:?}");
                w.set_block(p - IVec3::Y, Block::GLASS);
                for _ in 0..5 {
                    w.tick_redstone();
                }
                assert_eq!(w.get_block(p + IVec3::Y), Some(Block::WATER));
            }
        },
    );
}

#[test]
fn geyser_tags_change_the_actual_water_covered_potent_sulfur_state() {
    use voxelcraft::world::potent_sulfur::valid_state;
    with_tags(
        "geysers",
        &[
            ("block/causes_continuous_geyser_eruptions", &["stone", "dirt"]),
            ("block/causes_periodic_geyser_eruptions", &["sand", "dirt", "lava"]),
        ],
        |pack| {
            for (base, state) in [
                (Block::STONE, if pack { Potent::Continuous } else { Potent::Wet }),
                (Block::DIRT, if pack { Potent::Continuous } else { Potent::Wet }),
                (Block::SAND, if pack { Potent::Dormant } else { Potent::Wet }),
                (Block::LAVA, if pack { Potent::Dormant } else { Potent::Continuous }),
                (Block::MAGMA, if pack { Potent::Wet } else { Potent::Dormant }),
            ] {
                let mut w = world();
                let p = IVec3::new(8, 2, 8);
                w.set_block(p - IVec3::Y, base);
                w.set_block(p, g::potent(Potent::Dry));
                w.set_block(p + IVec3::Y, Block::WATER);
                assert_eq!(w.get_block(p).and_then(g::potent_state), Some(state), "{base:?}");
                w.set_block(p + IVec3::Y, Block::AIR);
                assert_eq!(w.get_block(p), Some(g::potent(Potent::Dry)));
            }
            assert_eq!(valid_state(Potent::Dry, Block::WATER, Block(38)), (Potent::Wet, false), "flowing lava");
        },
    );
}

#[test]
fn dispenser_preflight_and_the_three_skull_summon_use_the_same_base() {
    use voxelcraft::{
        entity::wither,
        world::{nether_biome_blocks::SOUL_SOIL, skulls},
    };
    with_tags("wither", &[("block/wither_summon_base_blocks", &["dirt"])], |pack| {
        for (base, works) in [(Block::DIRT, pack), (Block::SOUL_SAND, !pack), (SOUL_SOIL, !pack)] {
            let mut w = world();
            let mut e = Entities::new(5);
            let p = IVec3::new(12, 3, 12);
            w.set_block(p, base);
            for x in -1..=1 {
                w.set_block(p + IVec3::new(x, 1, 0), base);
            }
            let skull = p + IVec3::Y * 2;
            assert_eq!(wither::can_spawn_mob(|q| w.get_block(q), skull, w.min_y(), false), works);
            assert!(!wither::can_spawn_mob(|q| w.get_block(q), skull, w.min_y(), true));
            for x in -1..=1 {
                w.set_block(skull + IVec3::X * x, skulls::WITHER_SKELETON_SKULL);
            }
            wither::finish_withers(&mut w, &mut e, false);
            assert_eq!(e.count(K::Wither), usize::from(works));
            assert_eq!(w.get_block(p), Some(if works { Block::AIR } else { base }));
        }
    });
}

#[test]
fn curing_counts_only_tagged_neighbors_after_reload() {
    with_tags("curing", &[("block/speeds_up_zombie_villager_curing", &["dirt"])], |pack| {
        let mut c = ctx();
        c.players[0].targetable = false;
        c.raining = true;
        let p = IVec3::new(12, 1, 12);
        let mut e = Entities::new(11);
        e.spawn(K::ZombieVillager, p.as_dvec3() + DVec3::new(0.5, 0., 0.5));
        let mut saved: serde_json::Value = serde_json::from_str(&e.villagers_to_string()).unwrap();
        saved["mobs"][0]["weakness"] = json!(30.);
        let time_left = |e: &Entities| {
            let save: serde_json::Value = serde_json::from_str(&e.villagers_to_string()).unwrap();
            save["mobs"][0]["convert"].as_f64().unwrap()
        };
        for (base, accelerated) in [(Block::DIRT, pack), (Block::IRON_BARS, !pack)] {
            let mut w = world();
            for x in -2i32..=2 {
                for z in -2i32..=2 {
                    if x.abs() == 2 || z.abs() == 2 {
                        for y in 0..=1 {
                            w.set_block(p + IVec3::new(x, y, z), base);
                        }
                    }
                }
            }
            let mut restored = Entities::new(11);
            restored.load_villagers(&saved.to_string());
            assert!(restored.try_cure(0));
            let before = time_left(&restored);
            for _ in 0..240 {
                restored.update(0.25, &w, &c);
            }
            let progress = before - time_left(&restored);
            assert!(progress >= 59.98, "{progress}");
            assert_eq!(progress > 60.02, accelerated, "advanced {progress}s by {base:?}");
        }
    });
}

#[test]
fn strider_warmth_changes_ridden_motion() {
    use voxelcraft::player::{MoveInput, Player};
    with_tags("strider", &[("block/strider_warm_blocks", &["dirt"])], |pack| {
        let ride = |base| {
            let mut w = world();
            let p = IVec3::new(12, 1, 12);
            w.set_block(p - IVec3::Y, base);
            let pos = p.as_dvec3() + DVec3::new(0.5, 0., 0.5);
            let mut e = Entities::new(5);
            e.spawn(K::Strider, pos);
            // An ordinary strider samples the ground before mounting.
            e.update(0.05, &w, &ctx());
            let m = &mut e.mobs[0];
            m.pos = pos;
            m.vel = DVec3::ZERO;
            m.on_ground = true;
            let s = m.mount.as_mut().unwrap();
            s.rider = Some(PlayerId::HOST);
            s.slots[0] = Some(Stack::new(Item::SADDLE, 1));
            s.input(K::Strider, &Player::new(pos), MoveInput::default(), Some(Item::WARPED_FUNGUS_ON_A_STICK), None);
            e.update(0.05, &w, &ctx());
            (e.mobs[0].pos - pos).with_y(0.).length()
        };
        let cold = ride(Block::STONE);
        assert!(cold > 0.);
        assert_eq!(ride(Block::DIRT) > cold * 1.5, pack);
        assert_eq!(ride(Block::LAVA) > cold * 1.5, !pack);
    });
}
