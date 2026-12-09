//! v1.0 second gap round R13: trades and fishing draw from Java's world
//! random sequences.
//!
//! The expected picks come from Java 26.3 itself: `R13Trades.java` (in the
//! R13 verification record) compiled against the official server jar
//! drew `new RandomSequence(seed, Identifier.parse(key)).random()` for the
//! farmer's level 1 set and the wandering trader's `buying` set, removing
//! `nextInt(left)` of the tag's entries for each offer, as
//! `addOffersFromItemListingsWithoutDuplicates` does. None of those
//! entries has a random modifier or a predicate, so each draw is an offer.
use super::*;
use crate::world::loot::{RandomSequences, Xoroshiro};

fn def(id: &str) -> &'static TradeDef {
    trades::TRADES
        .iter()
        .map(|(_, _, d)| d)
        .chain(trades::WANDERING.iter().flat_map(|(_, _, set)| set.iter()))
        .find(|d| d.id == id)
        .unwrap()
}

fn plain(id: &str) -> Offer {
    def(id).offer(&mut crate::enchant::JavaRandom::new(0), "plains").unwrap()
}

/// A world seed, three farmers' picks in turn, then two traders'.
type Draws = (u64, [[&'static str; 2]; 3], [[&'static str; 2]; 2]);

/// Java's picks, per world seed.
const JAVA: [Draws; 3] = [
    (
        0,
        [
            ["carrot_emerald", "beetroot_emerald"],
            ["emerald_bread", "beetroot_emerald"],
            ["emerald_bread", "potato_emerald"],
        ],
        [["baked_potato_emerald", "milk_bucket_emerald"], ["fermented_spider_eye_emerald", "milk_bucket_emerald"]],
    ),
    (
        12345,
        [
            ["emerald_bread", "beetroot_emerald"],
            ["carrot_emerald", "beetroot_emerald"],
            ["wheat_emerald", "beetroot_emerald"],
        ],
        [["fermented_spider_eye_emerald", "hay_block_emerald"], ["milk_bucket_emerald", "baked_potato_emerald"]],
    ),
    (
        -4172144997902289642i64 as u64,
        [
            ["carrot_emerald", "beetroot_emerald"],
            ["potato_emerald", "carrot_emerald"],
            ["potato_emerald", "beetroot_emerald"],
        ],
        [["water_bucket_emerald", "milk_bucket_emerald"], ["water_bucket_emerald", "baked_potato_emerald"]],
    ),
];

#[test]
fn farmers_and_traders_draw_their_offers_from_javas_trade_set_sequences() {
    for (seed, farmers, traders) in JAVA {
        let mut sequences = RandomSequences::default();
        for (n, picks) in farmers.iter().enumerate() {
            let mut v = Villager::new(n as u64 + 1, 7);
            v.set_profession(Profession::Farmer);
            assert_eq!(v.trades_due, 1);
            v.fill_trades(&mut sequences, seed);
            assert_eq!(v.trades_due, 0);
            let want: Vec<Offer> = picks.iter().map(|p| plain(&format!("farmer/1/{p}"))).collect();
            let got: Vec<Offer> = v.offers.iter().flatten().copied().collect();
            assert_eq!(got, want, "seed {seed}, farmer {n}");
            // A save between villagers resumes the sequence where it was.
            sequences = RandomSequences::load(&sequences.serialize()).unwrap();
        }
        for (n, picks) in traders.iter().enumerate() {
            let mut v = Villager::new(n as u64 + 10, 7);
            v.wandering = true;
            v.trades_due = 1;
            v.fill_trades(&mut sequences, seed);
            let want: Vec<Offer> = picks.iter().map(|p| plain(&format!("wandering_trader/{p}"))).collect();
            let got: Vec<Offer> = v.offers.iter().flatten().take(2).copied().collect();
            assert_eq!(got, want, "seed {seed}, trader {n}");
            // Two `uncommon` and five `common` follow.
            assert_eq!(v.offers.iter().flatten().count(), 9);
        }
    }
}

#[test]
fn trade_sets_have_their_own_sequences_and_the_world_seed_matters() {
    let mut a = RandomSequences::default();
    let mut v = Villager::new(1, 1);
    v.set_profession(Profession::Librarian);
    v.fill_trades(&mut a, 99);
    assert!(a.sequences.contains_key("minecraft:trade_set/librarian/level_1"));
    assert_eq!(a.sequences.len(), 1);
    // The sequence advanced from its fresh state.
    assert_ne!(
        a.sequences["minecraft:trade_set/librarian/level_1"],
        Xoroshiro::sequence(99, "minecraft:trade_set/librarian/level_1")
    );
    // A promotion's set is its own sequence.
    v.level = 2;
    v.unlock();
    v.fill_trades(&mut a, 99);
    assert!(a.sequences.contains_key("minecraft:trade_set/librarian/level_2"));
    assert_eq!(v.offers.iter().flatten().count(), 4);
}

/// `Mth.nextInt(min, max)` draws nothing for a one-level enchantment, so a
/// librarian's book draws `nextInt(options)`, then only the additional
/// cost: the price follows the same sequence a second, fresh copy gives.
#[test]
fn enchanted_book_offers_draw_as_enchant_randomly_does() {
    let book = def("librarian/1/emerald_and_book_enchanted_book");
    for seed in 0..64u64 {
        let mut rng = Xoroshiro::sequence(seed, "minecraft:trade_set/librarian/level_1");
        let mut mirror = rng;
        let offer = book.offer(&mut rng, "plains").unwrap();
        use crate::world::loot::Random;
        let tradeable = crate::enchant::Enchantment::tradeable();
        let e = tradeable[mirror.bounded(tradeable.len() as u32) as usize];
        let max = e.def().max_level as i32;
        let level = if max <= 1 { 1 } else { mirror.bounded(max as u32) as i32 + 1 };
        let mut cost = 2 + mirror.bounded((5 + level * 10) as u32) as i32 + 3 * level;
        if trades::double_trade_price(e) {
            cost *= 2;
        }
        assert_eq!(offer.output.enchants.iter().next(), Some((e, level as u8)), "seed {seed}");
        assert_eq!(offer.cost.count as i32, cost.min(64), "seed {seed}");
        assert_eq!(rng, mirror, "seed {seed}: the same draws");
    }
}

#[test]
fn every_trade_names_an_item_the_game_has() {
    // The six items v0.15 Track H listed as missing are registered now, so
    // no entry is skipped and redrawn for a missing item. v1.9 Track 4:
    // 26.4's wandering trader icicle and ice crystal trades wait for v1.9
    // Track 2's items, which `26.4/registry_gaps.json` lists until then.
    let gaps: serde_json::Value =
        serde_json::from_str(include_str!("../../tests/fixtures/java/26.4/registry_gaps.json")).unwrap();
    for d in trades::TRADES.iter().map(|(_, _, d)| d).chain(trades::WANDERING.iter().flat_map(|(_, _, s)| s.iter())) {
        let gap = |name: &str| trades::item(name).is_none() && gaps["items"].get(name).is_some();
        if gap(d.wants.0) || gap(d.gives.0) || d.also.is_some_and(|(a, _)| gap(a)) {
            continue;
        }
        assert!(d.available(), "{}", d.id);
    }
}

#[test]
fn trades_due_and_the_game_clock_survive_a_save() {
    let mut e = Entities::new(3);
    e.spawn(MobKind::Villager, DVec3::ZERO);
    e.spawn(MobKind::WanderingTrader, DVec3::X * 4.0);
    {
        let v = e.mobs[0].villager.as_mut().unwrap();
        v.set_profession(Profession::Cleric);
        v.last_restock = 50_000;
        v.last_slept = Some(49_000);
    }
    let saved = e.villagers_to_string();
    assert!(saved.contains("\"clock\":\"game\""));
    let mut loaded = Entities::new(4);
    loaded.load_villagers(&saved);
    let v = loaded.mobs[0].villager.as_ref().unwrap();
    assert_eq!((v.trades_due, v.day_clock, v.last_restock, v.last_slept), (1, false, 50_000, Some(49_000)));
    assert_eq!(loaded.mobs[1].villager.as_ref().unwrap().trades_due, 1, "the trader's stock is still due");
}

/// An older save counted restocks and sleep on the day clock: the first
/// village pass moves them onto the game time, keeping the intervals.
#[test]
fn an_older_saves_day_clock_times_move_onto_the_game_time() {
    let mut e = Entities::new(5);
    e.spawn(MobKind::Villager, DVec3::ZERO);
    {
        let v = e.mobs[0].villager.as_mut().unwrap();
        v.set_profession(Profession::Mason);
        v.offers[0] = Some(plain("mason/1/clay_ball_emerald"));
        v.trades_due = 0;
        v.last_restock = 3 * 24000 + 5000;
        v.last_slept = Some(3 * 24000 + 1000);
    }
    let saved = e.villagers_to_string().replace("\"clock\":\"game\",", "");
    let mut loaded = Entities::new(6);
    loaded.load_villagers(&saved);
    assert!(loaded.mobs[0].villager.as_ref().unwrap().day_clock);
    // Day 3, tick 6000 of the day clock; the game time is 900000.
    loaded.village_day = 3;
    loaded.village_time = 0.25;
    loaded.game_time = 900_000;
    loaded.village_timer = 0.0;
    let w = crate::physics::test_util::Grid::flat(-1);
    loaded.village_upkeep(1.0, &w);
    let v = loaded.mobs[0].villager.as_ref().unwrap();
    assert!(!v.day_clock);
    assert_eq!(v.last_restock, 900_000 - 1000);
    assert_eq!(v.last_slept, Some(900_000 - 5000));
}

/// Java's `maybeDecayGossip` and `shouldRestock` read the game time: a
/// frozen day clock no longer stops them.
#[test]
fn restocks_follow_the_game_time_not_the_day_clock() {
    let mut v = Villager::new(1, 2);
    v.profession = Profession::Mason;
    v.offers[0] = Some(plain("mason/1/clay_ball_emerald"));
    v.offers[0].as_mut().unwrap().uses = 3;
    // The day clock stays on day 1 while 13000 ticks pass.
    assert!(v.restock(100, 1));
    v.offers[0].as_mut().unwrap().uses = 3;
    assert!(v.restock(2600, 1), "a second restock after 2400 ticks");
    v.offers[0].as_mut().unwrap().uses = 3;
    assert!(!v.restock(5100, 1), "at most two a day");
    assert!(v.restock(14_700, 1), "12000 game ticks later is a new day");
}

/// `Mob.aiStep`'s pickup: items whose box touches the villager's box grown
/// by `ITEM_PICKUP_REACH` (1, 0, 1).
#[test]
fn villagers_pick_up_from_their_box_grown_a_block_sideways() {
    let w = crate::physics::test_util::Grid::flat(-1);
    // The villager's box is 0.6 wide and 1.95 high; an item's 0.25 square.
    for (at, taken) in [
        (DVec3::new(1.4, 0.0, 0.0), true),
        (DVec3::new(1.45, 0.0, 0.0), false),
        (DVec3::new(1.4, 0.0, 1.4), true),
        (DVec3::new(0.0, 1.9, 0.0), true),
        (DVec3::new(0.0, 2.0, 0.0), false),
    ] {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Villager, DVec3::ZERO);
        e.items.push(super::super::ItemEntity::new(
            crate::inventory::Stack::new(Item::BREAD, 1),
            at,
            DVec3::ZERO,
            0.0,
            &mut super::super::Rng::new(1),
        ));
        e.villager_pickup(&w);
        assert_eq!(e.items.is_empty(), taken, "{at:?}");
    }
}
