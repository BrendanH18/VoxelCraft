use std::sync::Arc;

use super::*;
use crate::{
    entity::{Entities, PlayerId},
    world::{World, terrain::Generator},
};

fn fixture() -> serde_json::Value {
    serde_json::from_str(include_str!("../../../tests/fixtures/java/26.3/statistics.json")).unwrap()
}

fn session() -> PlayerSession {
    PlayerSession::new(PlayerId(1), DVec3::new(0.5, 70.0, 0.5))
}

#[test]
fn custom_statistics_match_java() {
    let java = fixture();
    let ours: Vec<_> = (Custom::ALL.iter())
        .map(|s| {
            let format = match s.format() {
                Format::Count => "default",
                Format::Tenths => "tenths",
                Format::Distance => "distance",
                Format::Time => "time",
            };
            format!("{}={format}={}", s.id(), s.label())
        })
        .collect();
    let java: Vec<_> = java["custom"].as_array().unwrap().iter().map(|s| s.as_str().unwrap()).collect();
    assert_eq!(ours, java);
}

#[test]
fn values_read_as_java_formats_them() {
    let java = fixture();
    let cases = java["formats"].as_array().unwrap();
    assert!(cases.len() > 90);
    for case in cases {
        let mut parts = case.as_str().unwrap().splitn(3, '=');
        let format = match parts.next().unwrap() {
            "default" => Format::Count,
            "tenths" => Format::Tenths,
            "distance" => Format::Distance,
            "time" => Format::Time,
            other => panic!("{other}"),
        };
        let value = parts.next().unwrap().parse().unwrap();
        assert_eq!(format.text(value), parts.next().unwrap(), "{case}");
    }
}

#[test]
fn every_item_block_and_mob_has_a_java_entry() {
    let r = registry();
    let items: Vec<_> = Item::all_items().filter(|&i| r.item(i).is_none()).map(|i| i.name().to_string()).collect();
    assert_eq!(items, Vec::<String>::new());
    let mobs: Vec<_> = MobKind::ALL.iter().filter(|&&k| r.mob(k).is_none()).collect();
    assert!(mobs.is_empty(), "{mobs:?}");
    let blocks: Vec<_> = (Item::all_items().filter_map(|i| i.block()))
        .filter(|&b| r.block(b).is_none())
        .map(|b| b.name().to_string())
        .collect();
    assert_eq!(blocks, Vec::<String>::new());
    let id = |i: Option<u16>| r.items[usize::from(i.unwrap())].0;
    assert_eq!(id(r.item(Item::CHARGED_CROSSBOW)), "crossbow");
    assert_eq!(id(r.item(Item::from(Block::STONE))), "stone");
}

#[test]
fn statistics_survive_a_save_and_an_old_save_loads() {
    let mut s = session();
    s.record(PlayerEvent::Mined(Block::STONE));
    s.record(PlayerEvent::Crafted(Item::STICK, 4));
    s.record(PlayerEvent::Killed(MobKind::Zombie));
    s.record(PlayerEvent::KilledByDragon);
    s.stats.add(Custom::WalkOneCm, 1234);
    let text = s.stats.serialize();
    assert!(text.contains("mined:stone=1") && text.contains("walk_one_cm=1234"), "{text}");
    assert_eq!(Stats::parse(&text), s.stats);

    // v1.0 to v1.3 saved custom statistics by their bare names.
    let old = Stats::parse("damage_taken=35,raid_trigger=2,raid_win=1,later_stat=7,bad=x");
    assert_eq!((old.get(Custom::DamageTaken), old.get(Custom::RaidTrigger), old.get(Custom::RaidWin)), (35, 2, 1));
    assert_eq!(Stats::parse(&old.serialize()), old);
    assert!(old.serialize().contains("later_stat=7"));
}

#[test]
fn a_session_counts_each_event_once_and_clears_them_each_tick() {
    let mut s = session();
    let (stone, stick) = (registry().block(Block::STONE).unwrap(), registry().item(Item::STICK).unwrap());
    s.record(PlayerEvent::Mined(Block::STONE));
    s.record(PlayerEvent::Dropped(Stack::new(Item::STICK, 3), 3));
    assert_eq!(s.events.len(), 2);
    assert_eq!(s.stats.counted(Type::Mined, stone), 1);
    assert_eq!((s.stats.counted(Type::Dropped, stick), s.stats.get(Custom::Drop)), (3, 1));
    let world = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
    s.tick_progress(&world, &Entities::new(5));
    assert!(s.events.is_empty());
    assert_eq!(s.stats.get(Custom::PlayTime), 1);
    assert_eq!(s.stats.counted(Type::Mined, stone), 1);
}

#[test]
fn deeds_wait_for_their_player_and_then_expire() {
    let mut deeds = Deeds::default();
    deeds.push(PlayerId(1), Deed::Stat(Custom::MobKills));
    deeds.push(PlayerId(2), Deed::Stat(Custom::FishCaught));
    assert_eq!(deeds.take(PlayerId(1)).len(), 1);
    assert!(deeds.take(PlayerId(1)).is_empty());
    for _ in 0..Deeds::WAIT {
        deeds.age();
    }
    assert!(deeds.take(PlayerId(2)).is_empty());
}

#[test]
fn worn_out_gear_counts_as_broken() {
    let mut s = session();
    s.inventory.slots[0] = Some(Stack::new(Item::BOW, 1));
    let mut entities = Entities::new(1);
    while !s.inventory.wear(0, 1) {}
    s.settle_deeds(&mut entities);
    let bow = registry().item(Item::BOW).unwrap();
    assert_eq!(s.stats.counted(Type::Broken, bow), 1);
    s.settle_deeds(&mut entities);
    assert_eq!(s.stats.counted(Type::Broken, bow), 1);
}

#[test]
fn a_death_counts_once_with_its_killer() {
    let mut s = session();
    let mut entities = Entities::new(1);
    s.stats.set(Custom::TimeSinceDeath, 50);
    s.vitals.death = Some("fell from a high place".into());
    s.count_death(&mut entities);
    s.count_death(&mut entities);
    assert_eq!((s.stats.get(Custom::Deaths), s.stats.get(Custom::TimeSinceDeath)), (1, 0));
}
