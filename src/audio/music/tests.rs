use super::*;

#[test]
fn java_delay_and_replacement_rules() {
    assert_eq!(Situation::Menu.rules(), Rules { min: 20, max: 600, replace: true });
    assert_eq!(Situation::Game.rules(), Rules { min: 12000, max: 24000, replace: false });
    assert_eq!(Situation::End.rules(), Rules { min: 6000, max: 24000, replace: true });
    for s in [Situation::Dragon, Situation::Credits] {
        assert_eq!(s.rules().max, 0);
    }
    for seed in 0..64 {
        let mut m = Manager::new(seed);
        for _ in 0..100 {
            assert_eq!(m.tick(Situation::Game, false), Action::None);
        }
        assert_eq!(m.tick(Situation::Game, false), Action::Start(Situation::Game));
        assert_eq!(m.tick(Situation::Creative, false), Action::None);
        assert_eq!(m.current, Some(Situation::Game));
        m.tick(Situation::Creative, true);
        assert!((11999..=23999).contains(&m.delay), "delay {}", m.delay);
        assert_eq!(m.tick(Situation::Dragon, false), Action::Start(Situation::Dragon));
        assert_eq!(m.tick(Situation::Credits, false), Action::Replace(Situation::Credits));
        let action = m.tick(Situation::Menu, false);
        assert!(matches!(action, Action::Stop | Action::Replace(Situation::Menu)));
        if action == Action::Stop {
            assert!(m.delay <= 9);
        }
    }
}

#[test]
fn completion_uses_the_new_situations_range_and_clamps_existing_delay() {
    let mut m = Manager::new(5);
    assert_eq!(m.tick(Situation::Dragon, false), Action::Start(Situation::Dragon));
    // End replacing Dragon schedules 0..3000, rather than 6000..24000.
    assert_eq!(m.tick(Situation::End, false), Action::Stop);
    assert!(m.delay < 3000);
    m.current = None;
    m.delay = 24000;
    m.tick(Situation::Menu, false);
    assert_eq!(m.delay, 599);
    m.current = Some(Situation::Game);
    m.delay = u32::MAX;
    m.tick(Situation::NetherWastes, true);
    assert!((11999..=23999).contains(&m.delay));
}

#[test]
fn situational_priority_and_underwater_latching() {
    let mut c = Context::default();
    assert_eq!(c.select(None), Situation::Menu);
    c.credits = true;
    assert_eq!(c.select(None), Situation::Credits);
    c.credits = false;
    c.title = false;
    c.creative = true;
    assert_eq!(c.select(None), Situation::Creative);
    c.underwater = true;
    c.biome = Biome::River;
    assert_eq!(c.select(None), Situation::Creative, "rivers do not have the ocean music tag");
    c.biome = Biome::Ocean;
    assert_eq!(c.select(None), Situation::Underwater);
    c.underwater = false;
    assert_eq!(c.select(Some(Situation::Underwater)), Situation::Underwater);
    c.dimension = Dimension::Nether;
    for s in [
        Situation::NetherWastes,
        Situation::CrimsonForest,
        Situation::WarpedForest,
        Situation::SoulSandValley,
        Situation::BasaltDeltas,
    ] {
        c.nether = s;
        assert_eq!(c.select(Some(Situation::Underwater)), s);
    }
    for b in crate::world::nether_biome::NetherBiome::ALL {
        assert_eq!(Situation::nether(b).name(), b.name(), "each Nether biome has its own palette");
    }
    c.dimension = Dimension::End;
    assert_eq!(c.select(None), Situation::End);
    c.dragon = true;
    assert_eq!(c.select(None), Situation::Dragon);
}

#[test]
fn composition_is_seeded_and_block_size_independent() {
    let render = |seed, variant, block_size| {
        let mut piece = Composition::new(Situation::Game, seed, variant);
        let mut out = vec![[0.0; 2]; RATE as usize * 16];
        for block in out.chunks_mut(block_size) {
            piece.render(block);
        }
        out
    };
    let a = render(42, 0, 512);
    assert_eq!(a, render(42, 0, 137));
    assert_ne!(a, render(43, 0, 512));
    assert_ne!(a, render(42, 1, 512));
}

#[test]
fn all_situations_have_safe_finite_levels_and_clean_boundaries() {
    for situation in Situation::ALL {
        for variant in 0..3 {
            let mut piece = Composition::new(situation, 127 + variant as u64, variant);
            let mut block = [[0.0f32; 2]; 512];
            let mut previous = [0.0f32; 2];
            let mut energy = 0.0f64;
            let mut sum = [0.0f64; 2];
            let mut peak = 0.0f32;
            let mut jump = 0.0f32;
            while !piece.finished() {
                piece.render(&mut block);
                for frame in block {
                    for ch in 0..2 {
                        assert!(frame[ch].is_finite());
                        peak = peak.max(frame[ch].abs());
                        jump = jump.max((frame[ch] - previous[ch]).abs());
                        sum[ch] += frame[ch] as f64;
                        energy += (frame[ch] as f64).powi(2);
                    }
                    previous = frame;
                }
            }
            let n = piece.frames() as f64;
            assert!(peak > 0.03 && peak < 0.5, "{situation:?}/{variant}: peak {peak}");
            assert!(jump < 0.06, "{situation:?}/{variant}: jump {jump}");
            assert!((energy / (2.0 * n)).sqrt() > 0.004, "nearly silent {situation:?}");
            assert!(sum.iter().all(|s| (s / n).abs() < 1e-4), "DC {sum:?}");
            assert_eq!(previous, [0.0; 2]);
        }
    }
}

#[test]
fn nullable_music_info_fades_then_waits_without_restarting() {
    let mut m = Manager::new(9);
    m.tick_info(MusicInfo { music: Some(Situation::Dragon), volume: 1.0 }, false);
    let silent = MusicInfo { music: None, volume: 0.0 };
    let mut stopped = false;
    for _ in 0..400 {
        stopped |= m.tick_info(silent, false) == Action::Stop;
    }
    assert!(stopped);
    assert!(m.current.is_none());
    assert_eq!(m.gain, 0.0);
    assert!(m.delay >= 100);
    assert_eq!(
        m.tick_info(MusicInfo { music: Some(Situation::Credits), volume: 0.7 }, false),
        Action::Start(Situation::Credits)
    );
    assert_eq!(m.gain, 0.7);
}

/// v1.7 Track 4: the sound event Java's `MusicManager` plays where the game
/// plays each situation (`BackgroundMusic.select`, `OverworldBiomes`).
#[test]
fn situations_name_javas_music_events() {
    let overworld = |biome, creative| Context { title: false, biome, creative, ..Context::default() };
    let event = |c: Context| c.java_event(c.select(None));
    assert_eq!(event(Context::default()), "music.menu");
    assert_eq!(event(overworld(Biome::Plains, false)), "music.game");
    assert_eq!(event(overworld(Biome::Plains, true)), "music.creative");
    // A biome's own music wins over creative music (it has no creative one).
    assert_eq!(event(overworld(Biome::Forest, true)), "music.overworld.forest");
    assert_eq!(event(overworld(Biome::DarkForest, false)), "music.overworld.forest");
    assert_eq!(event(overworld(Biome::FlowerForest, false)), "music.overworld.flower_forest");
    assert_eq!(event(overworld(Biome::OldGrowthSpruceTaiga, false)), "music.overworld.old_growth_taiga");
    assert_eq!(event(overworld(Biome::MangroveSwamp, false)), "music.overworld.swamp");
    assert_eq!(event(overworld(Biome::ErodedBadlands, false)), "music.overworld.badlands");
    assert_eq!(event(overworld(Biome::DeepDark, false)), "music.overworld.deep_dark");
    assert_eq!(event(overworld(Biome::Taiga, false)), "music.game", "taiga has no music of its own");
    let wet = Context { underwater: true, ..overworld(Biome::Ocean, false) };
    assert_eq!(event(wet), "music.under_water");
    let nether =
        Context { dimension: Dimension::Nether, nether: Situation::SoulSandValley, ..overworld(Biome::Plains, false) };
    assert_eq!(event(nether), "music.nether.soul_sand_valley");
    let end = Context { dimension: Dimension::End, dragon: true, ..overworld(Biome::Plains, false) };
    assert_eq!(event(end), "music.dragon");
    assert_eq!(event(Context { credits: true, ..end }), "music.credits");
    // v1.14 Track 15: a Single Biome world's Overworld plays the music its
    // biome has in Java 26.4.1 (`audio/background_music`), for a creative
    // player too; the End's and The Void have none.
    assert_eq!(event(overworld(Biome::CrimsonForest, false)), "music.nether.crimson_forest");
    assert_eq!(event(overworld(Biome::BasaltDeltas, true)), "music.nether.basalt_deltas");
    assert_eq!(event(overworld(Biome::EndHighlands, false)), "music.game");
    assert_eq!(event(overworld(Biome::TheVoid, true)), "music.creative");
    // Every biome's music is one of the events.
    for b in Biome::ALL {
        if let Some(e) = biome_music(b) {
            assert!(EVENTS.contains(&e), "{e}");
        }
    }
    assert_eq!(event_index("music.dragon"), 10);
}

/// v1.7 Track 4: what a pack's music event plays.
#[cfg(feature = "client")]
#[test]
fn pack_music_picks_the_game_s_own_a_file_or_nothing() {
    use crate::resource_pack::sounds::{Entry, Registration, Registry};
    use crate::resource_pack::stack::Stack;
    let stack = std::sync::Arc::new(Stack::vanilla());
    let mut registry = Registry::default();
    let reg = |entries| Registration { subtitle: None, vanilla: false, entries };
    registry.events.insert("minecraft:music.game".into(), reg(vec![Entry::Vanilla { weight: 37 }]));
    assert!(pack::Overrides::new(stack.clone(), registry.clone()).is_none(), "nothing changed");
    // `"replace": true, "sounds": []`: silence.
    registry.events.insert("minecraft:music.menu".into(), reg(vec![]));
    let o = pack::Overrides::new(stack.clone(), registry.clone()).expect("menu music changed");
    let mut rng = Rng(1);
    assert!(matches!(o.choose(event_index("music.menu"), &mut rng), pack::Choice::Silent));
    assert!(matches!(o.choose(event_index("music.game"), &mut rng), pack::Choice::Own));
    // A file no pack holds plays nothing.
    let mut file = crate::resource_pack::sounds::Sound::new("minecraft:music/menu/none".into());
    file.stream = true;
    registry.events.insert("minecraft:music.menu".into(), reg(vec![Entry::File(file)]));
    let o = pack::Overrides::new(stack, registry).unwrap();
    assert!(matches!(o.choose(event_index("music.menu"), &mut rng), pack::Choice::Silent));
}

#[test]
fn dimension_tracks_are_optional_and_biomes_replace_the_whole_selection() {
    use crate::world::custom_dimension::Visuals;
    use serde_json::json;
    let mut ctx = Context { title: false, dimension: Visuals::test_level(json!({})), ..Context::default() };
    assert_eq!(ctx.selection(), None);
    ctx.dimension = Visuals::test_level(json!({"skybox":"end"}));
    ctx.dragon = true;
    assert_eq!(ctx.selection(), None);
    ctx.dragon = false;
    ctx.dimension = Visuals::test_level(json!({"attributes":{
        "audio/music_volume":0.4,
        "audio/background_music":{
            "default":{"sound":"music.end","min_delay":3,"max_delay":3,"replace_current_music":true},
            "creative":{"sound":"music.overworld.swamp","min_delay":1,"max_delay":7},
            "underwater":{"sound":"music.nether.warped_forest","min_delay":3,"max_delay":5}
        }
    }}));
    assert_eq!(ctx.music_volume(), 0.4);
    let choice = ctx.selection().unwrap();
    assert_eq!(ctx.select(None), Situation::End);
    assert_eq!(ctx.track().unwrap().event, "music.end");
    assert_eq!(choice.situation, Situation::End);
    assert_eq!(choice.track.rules, Rules { min: 3, max: 3, replace: true });
    ctx.creative = true;
    assert_eq!(ctx.selection().unwrap().situation, Situation::Swamp);
    assert_eq!(ctx.java_event(ctx.select(None)), "music.overworld.swamp");
    ctx.underwater = true;
    assert_eq!(ctx.selection().unwrap().situation, Situation::WarpedForest);
    ctx.biome = Biome::FrozenOcean;
    assert_eq!(ctx.selection().unwrap().situation, Situation::WarpedForest);
    ctx.biome = Biome::River;
    assert_eq!(ctx.selection().unwrap().situation, Situation::Underwater);
    ctx.biome = Biome::Forest;
    assert_eq!(ctx.selection().unwrap().track.event, "music.overworld.forest");
    ctx.biome = Biome::BasaltDeltas;
    assert_eq!(ctx.selection().unwrap().situation, Situation::BasaltDeltas);
    ctx.biome = Biome::PaleGarden;
    assert_eq!(ctx.selection(), None);
    assert_eq!(ctx.music_volume(), 0.0);
    ctx.credits = true;
    assert_eq!(ctx.selection().unwrap().situation, Situation::Credits);
    assert_eq!(ctx.music_volume(), 1.0);
}

#[test]
fn dimension_track_rules_use_event_identity_and_custom_delays() {
    let mut manager = Manager::new(42);
    let info = MusicInfo { music: Some(Situation::Forest), volume: 0.5 };
    let rules = Rules { min: 3, max: 3, replace: false };
    for _ in 0..2 {
        assert_eq!(manager.tick_request(info, false, Some((rules, true))), Action::None);
    }
    assert_eq!(manager.tick_request(info, false, Some((rules, true))), Action::Start(Situation::Forest));
    assert_eq!(manager.gain, 0.5);
    assert_eq!(manager.tick_request(info, true, Some((rules, false))), Action::None);
    assert_eq!(manager.delay, 2);
    let immediate = Rules { min: 0, max: 0, replace: true };
    assert_eq!(manager.tick_request(info, false, Some((immediate, true))), Action::Start(Situation::Forest));
    assert_eq!(manager.tick_request(info, false, Some((immediate, false))), Action::None);
    // Two sound events can share the Forest fallback.
    assert_eq!(manager.tick_request(info, false, Some((immediate, true))), Action::Replace(Situation::Forest));
}
