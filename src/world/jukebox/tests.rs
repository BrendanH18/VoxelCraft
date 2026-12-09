use super::*;
use crate::world::terrain::Generator;
use std::sync::Arc;

fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(42)), Default::default(), 2);
    w.load_test_column(glam::IVec2::ZERO, 0);
    w
}

const P: IVec3 = IVec3::new(3, 10, 3);

#[test]
fn songs_match_java_26_4_jukebox_song_data() {
    // `data/minecraft/jukebox_song/*.json` (26.3's 22 and 26.4's Flurry):
    // (id, length_in_seconds, comparator_output).
    let java = [
        ("flurry", 154.0, 7),
        ("11", 71.0, 11),
        ("13", 178.0, 1),
        ("5", 178.0, 15),
        ("blocks", 345.0, 3),
        ("bounce", 234.0, 8),
        ("cat", 185.0, 2),
        ("chirp", 185.0, 4),
        ("creator", 176.0, 12),
        ("creator_music_box", 73.0, 11),
        ("far", 174.0, 5),
        ("lava_chicken", 134.0, 9),
        ("mall", 197.0, 6),
        ("mellohi", 96.0, 7),
        ("otherside", 195.0, 14),
        ("pigstep", 149.0, 13),
        ("precipice", 299.0, 13),
        ("relic", 218.0, 14),
        ("stal", 150.0, 8),
        ("strad", 188.0, 9),
        ("tears", 175.0, 10),
        ("wait", 238.0, 12),
        ("ward", 251.0, 10),
    ];
    assert_eq!(java.len(), SONGS.len());
    for (id, seconds, comparator) in java {
        let disc = disc_named(&format!("minecraft:music_disc_{id}")).unwrap_or_else(|| panic!("{id}"));
        let (_, song) = song_of(disc).unwrap();
        assert_eq!((song.seconds, song.comparator), (seconds, comparator), "{id}");
        assert_eq!(Item::from_name(&format!("music_disc_{id}")), Some(disc), "{id}");
        assert_eq!(disc.max_stack(), 1);
    }
    // `lengthInTicks` is `ceil(seconds * 20)`; a song has finished 20 ticks after it.
    let (_, eleven) = song_of(disc_named("music_disc_11").unwrap()).unwrap();
    assert_eq!(eleven.length_ticks(), 1420);
    assert!(!eleven.finished(1439) && eleven.finished(1440));
    // Java's rare discs, and the ids of the other track B items.
    for (item, rare) in [(DISC_OTHERSIDE, true), (disc_named("music_disc_pigstep").unwrap(), true), (DISC_5, false)] {
        assert_eq!(item.is_rare(), rare);
    }
    assert_eq!(Item::from_name("echo_shard"), Some(ECHO_SHARD));
    assert_eq!(Item::from_name("recovery_compass"), Some(RECOVERY_COMPASS));
    assert_eq!(Item::from_name("disc_fragment_5"), Some(DISC_FRAGMENT_5));
    assert_eq!(
        (ECHO_SHARD.0, RECOVERY_COMPASS.0, DISC_FRAGMENT_5.0, DISC_FIRST, ITEM_END),
        (1430, 1431, 1432, 1433, 1455)
    );
    assert_eq!(DISC_5, disc_named("music_disc_5").unwrap());
    for item in items().chain([FLURRY]) {
        assert!(item.is_valid() && item.icon_layer().is_some(), "{}", item.name());
        assert!(Item::creative_palette().any(|i| i == item));
    }
}

/// v1.9 Track 6: `music_disc_flurry` (26.4's `Items`, `flurry.json` and
/// `en_us.json`): item 2285, song 22, `Rarity.UNCOMMON` like the other
/// discs but the four rare ones, its own icon layer, and an original score.
#[test]
fn the_flurry_disc_matches_java_26_4() {
    assert_eq!(FLURRY, Item(2285));
    assert_eq!(disc_named("minecraft:music_disc_flurry"), Some(FLURRY));
    assert_eq!(Item::from_name("music_disc_flurry"), Some(FLURRY));
    let (index, song) = song_of(FLURRY).unwrap();
    assert_eq!((index, song.id, song.seconds, song.comparator), (FLURRY_SONG, "flurry", 154.0, 7));
    assert_eq!(song.length_ticks(), 3080);
    assert_eq!(disc(FLURRY_SONG), FLURRY);
    assert_eq!(FLURRY.name(), "music disc flurry");
    assert_eq!(song_title(FLURRY_SONG), "Music Disc Flurry");
    assert_eq!(FLURRY.max_stack(), 1);
    assert!(FLURRY.is_uncommon() && !FLURRY.is_rare());
    // Every disc but the rare four is uncommon, as are the track's other items.
    for (i, song) in SONGS.iter().enumerate() {
        assert_eq!(disc(i).is_uncommon(), !song.rare, "{}", song.id);
        assert_eq!(disc(i).is_rare(), song.rare, "{}", song.id);
    }
    assert!(ECHO_SHARD.is_uncommon() && RECOVERY_COMPASS.is_uncommon() && DISC_FRAGMENT_5.is_uncommon());
    // The item one past the Track B discs isn't a disc.
    assert_eq!(song_of(Item(ITEM_END)), None);
    assert_eq!(FLURRY.icon_layer(), Some(t26::FLURRY_ICON));
    assert!((t26::END as u32) <= crate::world::block::tex::COUNT);
    // A round icon: opaque in the middle, clear in the corners.
    assert_eq!(pixel(t26::FLURRY_ICON, 8, 8)[3], 255);
    assert_eq!(pixel(t26::FLURRY_ICON, 0, 0)[3], 0);
    // After every older palette entry, so older palette codes keep their
    // items (`app::lan`'s palette test pins v1.9's order).
    let palette: Vec<Item> = Item::creative_palette().collect();
    let at = |item: Item| palette.iter().position(|&p| p == item).unwrap();
    assert!(at(FLURRY) > at(crate::entity::crystal::END_CRYSTAL));
    // The score: chimes from the start, the closing chord on the last bar,
    // and silence after the song's length.
    let notes: Vec<_> = (0..song.length_ticks()).flat_map(|t| tune(FLURRY_SONG, t)).collect();
    assert!(notes.iter().any(|n| n.instrument == crate::world::gadgets::Instrument::Chime as u8));
    assert!(notes.iter().any(|n| n.instrument == crate::world::gadgets::Instrument::Bell as u8));
    assert!(notes.iter().any(|n| n.instrument == crate::world::gadgets::Instrument::Flute as u8));
    assert_eq!(tune(FLURRY_SONG, 3080).count(), 0);
}

#[test]
fn blocks_match_java_properties() {
    assert_eq!(Block::from_name("jukebox"), Some(JUKEBOX));
    assert_eq!(Block::from_name("reinforced_deepslate"), Some(REINFORCED_DEEPSLATE));
    assert_eq!((JUKEBOX.hardness(), JUKEBOX.blast_resistance()), (2.0, 6.0));
    assert_eq!((REINFORCED_DEEPSLATE.hardness(), REINFORCED_DEEPSLATE.blast_resistance()), (55.0, 1200.0));
    assert_eq!(JUKEBOX_WITH_RECORD.drop(), Some(Item::from_block(JUKEBOX)));
    assert_eq!(REINFORCED_DEEPSLATE.drop(), None);
    assert_eq!(JUKEBOX.best_tool(), Some(crate::item::ToolKind::Axe));
    assert!(JUKEBOX.ignited_by_lava() && !REINFORCED_DEEPSLATE.ignited_by_lava());
    assert!(JUKEBOX.is_opaque() && REINFORCED_DEEPSLATE.is_opaque());
    assert!(piston_immovable(REINFORCED_DEEPSLATE) && piston_immovable(JUKEBOX_WITH_RECORD));
    assert!(Block::creative_palette().any(|b| b == JUKEBOX));
    assert!(Block::creative_palette().any(|b| b == REINFORCED_DEEPSLATE));
    assert!(!Block::creative_palette().any(|b| b == JUKEBOX_WITH_RECORD));
    for layer in t::BASE..t::END {
        assert!((layer as u32) < crate::world::block::tex::COUNT);
        assert_eq!(pixel(layer, 3, 3)[3], 255);
    }
}

#[test]
fn a_record_plays_for_its_length_with_signal_events_and_notes() {
    let mut w = world();
    w.set_block(P, JUKEBOX);
    let disc = disc_named("music_disc_11").unwrap();
    assert!(!w.insert_disc(P, Stack::new(Item::STICK, 1)));
    assert!(w.insert_disc(P, Stack::new(disc, 1)));
    assert!(!w.insert_disc(P, Stack::new(disc, 1)), "already holds a record");
    assert_eq!(w.get_block(P), Some(JUKEBOX_WITH_RECORD));
    assert_eq!(w.records_started, vec![(P, 14)]);
    assert_eq!(w.redstone_power(P + IVec3::X), 15);
    assert_eq!(w.container_signal(P), Some(11));
    let mut plays = 0;
    let mut notes = 0;
    for tick in 0..1440u64 {
        w.tick_jukeboxes();
        assert!(w.jukebox_playing(P), "tick {tick}");
        for (p, e) in std::mem::take(&mut w.jukebox_events) {
            assert_eq!((p, e), (P, JukeboxEvent::Play));
            assert!(tick.is_multiple_of(20));
            plays += 1;
        }
        notes += w.records.len();
        assert!(w.records.iter().all(|n| n.pos == P && n.pitch <= 24 && n.instrument < 16));
        assert!(tick < 1420 || w.records.is_empty(), "silence after the song's length");
        w.records.clear();
    }
    assert_eq!(plays, 72);
    assert!(notes > 100, "the tune plays: {notes} notes");
    w.tick_jukeboxes();
    assert!(!w.jukebox_playing(P));
    assert_eq!(w.jukebox_events, vec![(P, JukeboxEvent::Stop)]);
    // The record stays; the signal stops; the comparator still reads it.
    assert_eq!(w.get_block(P), Some(JUKEBOX_WITH_RECORD));
    assert_eq!(w.redstone_power(P + IVec3::X), 0);
    assert_eq!(w.container_signal(P), Some(11));
    assert_eq!(w.eject_disc(P).map(|s| s.item), Some(disc));
    assert_eq!(w.container_signal(P), Some(0));
    assert_eq!(w.get_block(P), Some(JUKEBOX));
}

#[test]
fn jukeboxes_save_and_reload_mid_song_and_breaking_pops_the_record() {
    let mut w = world();
    w.set_block(P, JUKEBOX);
    let disc = disc_named("music_disc_cat").unwrap();
    let mut named = Stack::new(disc, 1);
    named.name = crate::inventory::StackName::new("Kitty").unwrap();
    assert!(w.insert_disc(P, named));
    for _ in 0..300 {
        w.tick_jukeboxes();
    }
    let saved = w.jukeboxes_to_string();
    let mut loaded = world();
    loaded.set_block(P, JUKEBOX_WITH_RECORD);
    loaded.load_jukeboxes(&saved);
    assert_eq!(loaded.jukebox(P), w.jukebox(P));
    assert_eq!(loaded.jukebox(P).unwrap().playing, Some(300));
    assert_eq!(loaded.jukebox(P).unwrap().record, Some(named));
    assert_eq!(loaded.jukeboxes_to_string(), saved);
    // The same notes continue from where they were.
    w.records.clear();
    w.tick_jukeboxes();
    loaded.tick_jukeboxes();
    assert_eq!(w.records, loaded.records);
    // A song saved after it had finished doesn't resume, but keeps its record.
    let done = format!("[[{},{},{}],\"{}:1\",{}]", P.x, P.y, P.z, disc.0, 185 * 20 + 20);
    let mut late = world();
    late.load_jukeboxes(&format!("[{done}]"));
    assert_eq!(late.jukebox(P).unwrap().playing, None);
    assert_eq!(late.jukebox(P).unwrap().record.map(|s| s.item), Some(disc));
    // Breaking the jukebox drops it and its record and stops the song.
    w.jukebox_events.clear();
    w.drops.clear();
    w.set_block(P, Block::AIR);
    assert!(w.drops.iter().any(|(_, s)| s.item == disc && s.name.as_str() == Some("Kitty")));
    assert_eq!(w.jukebox_events, vec![(P, JukeboxEvent::Stop)]);
    assert!(w.jukebox(P).is_none());
    // Empty jukeboxes aren't saved.
    w.set_block(P, JUKEBOX);
    assert_eq!(w.jukeboxes_to_string(), "[]");
}

/// A world with a jukebox at `P` and a chest above it.
fn playlist_world(slots: &[(usize, Item)]) -> World {
    let mut w = world();
    w.set_block(P, JUKEBOX);
    w.set_block(P + IVec3::Y, Block::CHEST);
    for &(i, item) in slots {
        assert!(w.set_chest_slot(P + IVec3::Y, i, Some(Stack::new(item, 1))));
    }
    w
}

/// Ticks the world's jukeboxes until a song starts, returning the ticks
/// taken and the song.
fn until_next_song(w: &mut World, limit: u64) -> (u64, usize) {
    w.records_started.clear();
    for t in 0..limit {
        w.tick_jukeboxes();
        if let Some(&(p, song)) = w.records_started.first() {
            assert_eq!(p, P);
            return (t, song);
        }
    }
    panic!("no song started in {limit} ticks");
}

/// v1.9 Track 6 (`JukeboxBlock`, 26.4): `playlist_mode` is set while a
/// single chest, trapped chest or copper chest is directly above, kept
/// with `has_record`, and cleared when it goes or becomes a double half.
#[test]
fn playlist_mode_follows_a_single_chest_above() {
    let mut w = world();
    let above = P + IVec3::Y;
    w.set_block(above, Block::CHEST);
    // `getStateForPlacement`.
    w.set_block(P, JUKEBOX);
    assert_eq!(w.get_block(P), Some(JUKEBOX_PLAYLIST));
    assert!(w.insert_disc(P, Stack::new(disc(10), 1)));
    assert_eq!(w.get_block(P), Some(JUKEBOX_PLAYLIST_WITH_RECORD));
    // `neighborChanged` / `updateShape`.
    w.set_block(above, Block::AIR);
    assert_eq!(w.get_block(P), Some(JUKEBOX_WITH_RECORD));
    for (chest, listed) in [
        (crate::world::utilities::TRAPPED_CHEST, true),
        (Block::from_name("waxed_oxidized_copper_chest").unwrap(), true),
        (Block::from_name("copper_chest").unwrap(), true),
        (Block::CHEST, true),
        // A double chest's half, a barrel, an ender chest: not playlists.
        (Block(super::super::double_chest::PLAIN_DOUBLE), false),
        (Block::BARREL, false),
        (Block::STONE, false),
    ] {
        w.set_block(above, chest);
        assert_eq!(w.get_block(P), Some(state(true, listed)), "{}", chest.name());
        assert_eq!(w.jukebox_playlist_container(P), listed, "{}", chest.name());
    }
    // Every state is the jukebox: name, drops, tool and hardness.
    for b in [JUKEBOX_PLAYLIST, JUKEBOX_PLAYLIST_WITH_RECORD] {
        assert!(is_jukebox(b) && playlist_mode(b) && owns(b.0));
        assert_eq!(b.name(), "jukebox");
        assert_eq!(b.drop(), Some(Item::from_block(JUKEBOX)));
        assert_eq!(b.best_tool(), Some(crate::item::ToolKind::Axe));
        assert_eq!((b.hardness(), b.blast_resistance()), (2.0, 6.0));
        assert!(b.is_opaque() && piston_immovable(b));
        assert_eq!(b.info().tex, JUKEBOX.info().tex);
    }
    // Java 26.4's `cube_bottom_top`: its own bottom.
    assert_eq!(JUKEBOX.info().tex[3], t26::JUKEBOX_BOTTOM);
    assert_eq!(pixel(t26::JUKEBOX_BOTTOM, 3, 3)[3], 255);
}

/// v1.9 Track 6 (`JukeboxBlockEntity`, 26.4): an empty jukebox in
/// playlist mode takes the chest's first disc; each finished song swaps
/// with the next disc in slot order, skipping empty slots and other items,
/// and the playlist loops.
#[test]
fn a_playlist_plays_the_chest_discs_in_slot_order_and_loops() {
    let eleven = disc_named("music_disc_11").unwrap();
    let mellohi = disc_named("music_disc_mellohi").unwrap();
    let mut w = playlist_world(&[(0, eleven), (1, Item::STICK), (3, mellohi)]);
    let above = P + IVec3::Y;
    assert_eq!(w.jukebox_playing_next(P), Some(0));
    // `tickWithoutRecord` → `tryToAdvancePlaylist(false)` on the first tick.
    assert_eq!(until_next_song(&mut w, 5), (0, 14));
    assert_eq!(w.get_block(P), Some(JUKEBOX_PLAYLIST_WITH_RECORD));
    assert_eq!(w.chest_slot(above, 0), None, "the disc moved into the jukebox");
    assert_eq!(w.jukebox(P).unwrap().playlist, Some(0));
    assert_eq!(w.jukebox_playing_next(P), Some(3));
    assert_eq!(w.redstone_power(P + IVec3::X), 15);
    assert_eq!(w.container_signal(P), Some(11));
    // 11 lasts 71 s; 20 ticks of silence; then mellohi swaps in from slot 3.
    let (t, song) = until_next_song(&mut w, 2000);
    assert_eq!((t, song), (1440, 10));
    assert_eq!(w.chest_slot(above, 3).map(|s| s.item), Some(eleven));
    assert_eq!(w.chest_slot(above, 1).map(|s| s.item), Some(Item::STICK));
    assert_eq!(w.jukebox(P).unwrap().playlist, Some(3));
    assert_eq!(w.container_signal(P), Some(7));
    // Then round again: slot 3 holds 11 now.
    let (_, song) = until_next_song(&mut w, 3000);
    assert_eq!(song, 14);
    assert_eq!(w.chest_slot(above, 3).map(|s| s.item), Some(mellohi));
    assert_eq!(w.jukebox(P).unwrap().playlist, Some(3));
}

/// v1.9 Track 6: with no other disc in the chest the record plays again
/// (`replayCurrentSong`); ejecting a record in playlist mode pops it out
/// 2.2 above the jukebox and the next tick plays the next disc; music
/// notes rise from above the chest.
#[test]
fn a_playlist_replays_alone_and_ejecting_skips_a_song() {
    let eleven = disc_named("music_disc_11").unwrap();
    let mut w = playlist_world(&[]);
    assert!(w.insert_disc(P, Stack::new(eleven, 1)));
    // The notes rise from 2.2 above the jukebox, over the chest.
    w.particles = Default::default();
    w.tick_jukeboxes();
    let notes: Vec<_> = w
        .particles
        .drain()
        .filter_map(|r| match r {
            crate::particles::Request::Burst(b) if b.kind == crate::particles::Kind::Note => Some(b.pos),
            _ => None,
        })
        .collect();
    assert_eq!(notes, vec![P.as_dvec3() + DVec3::new(0.5, f64::from(2.2_f32), 0.5)]);
    let (_, song) = until_next_song(&mut w, 2000);
    assert_eq!(song, 14, "it plays again");
    assert_eq!(w.jukebox(P).unwrap().playlist, None);
    // Eject to skip: the next disc in the chest plays on the next tick.
    let mellohi = disc_named("music_disc_mellohi").unwrap();
    assert!(w.set_chest_slot(P + IVec3::Y, 5, Some(Stack::new(mellohi, 1))));
    assert_eq!(w.eject_disc(P).map(|s| s.item), Some(eleven));
    assert_eq!(
        w.take_item_pops(),
        vec![(P.as_dvec3() + DVec3::new(0.5, f64::from(2.2_f32), 0.5), Stack::new(eleven, 1))]
    );
    assert_eq!(w.get_block(P), Some(JUKEBOX_PLAYLIST));
    assert_eq!(until_next_song(&mut w, 5), (0, 10));
    assert_eq!(w.chest_slot(P + IVec3::Y, 5), None);
    // A hopper taking the record out (`splitTheItem`) skips the same way.
    assert!(w.set_chest_slot(P + IVec3::Y, 8, Some(Stack::new(eleven, 1))));
    assert!(w.set_jukebox_record(P, None));
    assert!(w.take_item_pops().is_empty(), "nothing pops out");
    assert_eq!(until_next_song(&mut w, 5), (0, 14));
    // Out of playlist mode a record pops out 1.01 above, within 0.35 of the middle.
    w.set_block(P + IVec3::Y, Block::AIR);
    assert_eq!(w.eject_disc(P).map(|s| s.item), Some(eleven));
    let pops = w.take_item_pops();
    let [(at, _)] = pops[..] else { panic!("one pop") };
    assert_eq!(at.y, f64::from(P.y) + 1.01);
    assert!((at.x - f64::from(P.x) - 0.5).abs() <= 0.35 && (at.z - f64::from(P.z) - 0.5).abs() <= 0.35);
}

/// v1.9 Track 6: the playlist position saves (`playlist_position`, as a
/// fourth element) and reloads, and an empty playlist jukebox is saved so
/// it still plays the chest's discs after a reload. Older entries load.
#[test]
fn playlist_positions_save_and_reload() {
    let eleven = disc_named("music_disc_11").unwrap();
    let cat = disc_named("music_disc_cat").unwrap();
    let mut w = playlist_world(&[(2, eleven), (6, cat)]);
    until_next_song(&mut w, 5);
    for _ in 0..40 {
        w.tick_jukeboxes();
    }
    let saved = w.jukeboxes_to_string();
    assert_eq!(saved, format!("[[[{},{},{}],\"{}:1\",40,2]]", P.x, P.y, P.z, eleven.0));
    let mut loaded = playlist_world(&[(6, cat)]);
    loaded.load_jukeboxes(&saved);
    assert_eq!(
        loaded.jukebox(P).map(|j| (j.record, j.playing, j.playlist)),
        Some((Some(Stack::new(eleven, 1)), Some(40), Some(2)))
    );
    assert_eq!(loaded.jukeboxes_to_string(), saved);
    assert_eq!(loaded.jukebox_playing_next(P), Some(6));
    // An empty jukebox in playlist mode with a position, mid-skip.
    assert_eq!(w.eject_disc(P).map(|s| s.item), Some(eleven));
    let skipped = w.jukeboxes_to_string();
    assert_eq!(skipped, format!("[[[{},{},{}],\"-\",null,2]]", P.x, P.y, P.z));
    let mut loaded = playlist_world(&[(6, cat)]);
    loaded.set_block(P, Block::AIR);
    loaded.load_jukeboxes(&skipped);
    loaded.set_block(P, JUKEBOX_PLAYLIST);
    assert_eq!(until_next_song(&mut loaded, 5), (0, 1));
    assert_eq!(loaded.jukebox(P).unwrap().playlist, Some(6));
    // An empty playlist jukebox without a position is saved too, and plays
    // after a reload in which nothing changes the block.
    let empty = playlist_world(&[]);
    let text = empty.jukeboxes_to_string();
    assert_eq!(text, format!("[[[{},{},{}],\"-\",null]]", P.x, P.y, P.z));
    let mut fresh = world();
    fresh.load_jukeboxes(&text);
    assert!(fresh.jukebox(P).is_some_and(|j| j.listed && j.record.is_none()), "it ticks");
}

#[test]
fn every_tune_is_original_deterministic_and_in_range() {
    for (i, song) in SONGS.iter().enumerate() {
        let a: Vec<_> = (0..song.length_ticks()).flat_map(|t| tune(i, t)).collect();
        let b: Vec<_> = (0..song.length_ticks()).flat_map(|t| tune(i, t)).collect();
        assert_eq!(a, b);
        assert!(a.len() as u64 > song.length_ticks() / 20, "{}: {} notes", song.id, a.len());
        assert!(a.iter().all(|n| n.pitch <= 24 && n.gain > 0.0 && n.gain <= 1.0));
    }
    // Discs don't share a score.
    let first: Vec<Vec<_>> = (0..SONGS.len()).map(|i| (0..400).flat_map(|t| tune(i, t)).collect()).collect();
    for i in 0..first.len() {
        for j in i + 1..first.len() {
            assert_ne!(first[i], first[j], "{} and {}", SONGS[i].id, SONGS[j].id);
        }
    }
}

#[test]
fn ancient_city_chests_roll_their_java_tables() {
    use crate::world::loot::table;
    let mut seen = rustc_hash::FxHashSet::default();
    let mut swift = false;
    for seed in 0..400 {
        let chest = table(seed, "ancient_city");
        for s in chest.slots.iter().flatten() {
            assert!(s.item.is_valid() && s.count <= s.item.max_stack());
            seen.insert(s.item);
            swift |= s.item == Item::ENCHANTED_BOOK && s.enchants.level(crate::enchant::Enchantment::SwiftSneak) > 0;
        }
        for s in table(seed, "ancient_city_ice_box").slots.iter().flatten() {
            assert!(
                [Item::SUSPICIOUS_STEW, Item::GOLDEN_CARROT, Item::BAKED_POTATO, Item::SNOWBALL].contains(&s.item)
                    || s.item == Item::from_block(crate::world::gadgets::PACKED_ICE),
                "{}",
                s.item.name()
            );
        }
    }
    for item in [ECHO_SHARD, DISC_FRAGMENT_5, DISC_OTHERSIDE, disc_named("music_disc_13").unwrap()] {
        assert!(seen.contains(&item), "{}", item.name());
    }
    assert!(seen.contains(&Item::from_block(crate::world::cave_blocks::SCULK_CATALYST)));
    assert!(swift, "swift sneak books");
}
