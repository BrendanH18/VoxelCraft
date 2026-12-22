//! STR-03. The same player actions as one-shot commands and as the menu
//! transactions used by desktop, controller and LAN screens.
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::{
    agent::{Agent, Command},
    crafting::book::{RecipeBook, RecipeId},
    enchant::{Enchantment, Enchants},
    entity::{
        Entities, MobKind, PlayerId,
        villager::{Offer, Profession, Villager},
    },
    inventory::{Inventory, Stack},
    item::{Item, Tier, ToolKind},
    rules::GameMode,
    session::{
        PlayerSession,
        interact::{UseContext, Used},
        stats::{self, Custom, Stats, Type},
        workstations::{Take, Workstation},
    },
    simulation::experience::Experience,
    world::{
        World,
        block::Block,
        chunk::ChunkData,
        storage::{LevelInfo, Storage},
        terrain::Generator,
    },
};

const PLAYER: PlayerId = PlayerId(17);
const FEET: DVec3 = DVec3::new(7.5, 150.0, 10.5);
const CELL: IVec3 = IVec3::new(10, 151, 10);
const MERCHANT: DVec3 = DVec3::new(9.5, 150.0, 10.5);
const SEED: u64 = 73;

fn one(item: Item) -> Stack {
    Stack::new(item, 1)
}

fn sword(tier: Tier) -> Stack {
    one(Item::tool(ToolKind::Sword, tier))
}

fn worn() -> Stack {
    Stack { damage: 400, enchants: Enchants::NONE.with(Enchantment::Sharpness, 1), ..sword(Tier::Diamond) }
}

fn world() -> World {
    let mut w = World::new_remote(Arc::new(Generator::new(SEED)), 2);
    w.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    w.set_block(CELL - IVec3::Y, Block::STONE);
    w
}

fn merchant(e: &mut Entities) -> u64 {
    e.spawn(MobKind::Villager, MERCHANT);
    let m = e.mobs.last_mut().unwrap();
    m.age = 0;
    let v = m.villager.as_mut().unwrap();
    v.profession = Profession::Farmer;
    v.map_variant = Some("plains".into());
    v.offers = [None; 10];
    v.offers[2] = Some(Offer {
        cost: Stack::new(Item::EMERALD, 5),
        second: Some(one(Item::BOOK)),
        output: Stack::new(Item::BREAD, 6),
        uses: 0,
        max_uses: 3,
        xp: 2,
        demand: 0,
        multiplier: 0.05,
    });
    v.heroes = vec![(PLAYER, 0)];
    v.id
}

fn villager(e: &Entities, id: u64) -> &Villager {
    e.merchant(id).unwrap().villager.as_ref().unwrap()
}

fn xp(e: &Entities) -> u32 {
    e.orbs.iter().map(|o| o.value * o.count).sum()
}

fn crafted(stats: &Stats, item: Item) -> u32 {
    stats.counted(Type::Crafted, stats::registry().item(item).unwrap())
}

fn act(a: &mut Agent, text: &str, w: &mut World, e: &mut Entities) -> Result<(), String> {
    a.execute(Command::parse(text).unwrap(), w, e, &[])
}

#[test]
fn invalid_commands_never_supply_missing_or_duplicate_ingredients() {
    let mut w = world();
    let mut e = Entities::new(SEED);
    let mut a = Agent::new(FEET);
    a.vitals.xp.add_levels(12);
    a.inventory.slots[0] = Some(worn());
    a.inventory.slots[2] = Some(one(Item::STICK));
    a.inventory.slots[3] = Some(Stack::new(Item::DIAMOND, 0));
    for (block, bad) in [
        (Block::GRINDSTONE, ["grindstone 1", "grindstone 2", "grindstone 3"]),
        (Block::ANVIL, ["anvil 1", "anvil 3", "anvil 4"]),
        (Block::SMITHING_TABLE, ["smithing", "anvil name Wrong", "grindstone"]),
    ] {
        w.set_block(CELL, block);
        let before = a.inventory.clone();
        for cmd in bad {
            assert!(act(&mut a, cmd, &mut w, &mut e).is_err(), "{cmd}");
            assert_eq!(a.inventory, before);
            assert_eq!(a.vitals.xp.level, 12);
            assert_eq!(w.get_block(CELL), Some(block));
            assert_eq!(xp(&e), 0);
        }
    }
    w.set_block(CELL, Block::GRINDSTONE);
    a.selected = 1;
    assert!(act(&mut a, "grindstone 1", &mut w, &mut e).is_err());
    assert_eq!(a.inventory.get(0), Some(worn()));
    assert_eq!(a.inventory.get(1), None);
    a.selected = 0;
    assert!(a.execute(Command::Grindstone(Some(usize::MAX)), &mut w, &mut e, &[]).is_err());
    w.set_block(CELL, Block::ANVIL);
    assert!(a.execute(Command::AnvilName("a".repeat(51)), &mut w, &mut e, &[]).is_err());
    assert!(a.execute(Command::Anvil(9), &mut w, &mut e, &[]).is_err());
    assert_eq!(a.inventory.get(0), Some(worn()));
    assert_eq!(a.vitals.xp.level, 12);
}

#[test]
fn repair_checks_cost_mode_and_actual_inputs_and_never_reuses_a_name() {
    let mut w = world();
    let mut e = Entities::new(SEED);
    let mut a = Agent::new(FEET);
    let station = Workstation::Anvil(CELL);
    w.set_block(CELL, Block::ANVIL);
    a.work = [Some(worn()), Some(Stack::new(Item::DIAMOND, 5)), None];
    assert_eq!(a.repair_preview(station).unwrap().0.cost, 2);
    let before = a.work;
    assert!(a.take_work_result(station, Take::Cursor, &mut w, &mut e).is_err());
    assert_eq!(a.work, before);
    a.vitals.xp.add_levels(50);
    a.work[0].as_mut().unwrap().repair_cost = 39;
    assert!(a.repair_preview(station).unwrap().1);
    assert!(a.take_work_result(station, Take::Cursor, &mut w, &mut e).is_err());
    assert_eq!(a.vitals.xp.level, 50);
    assert_eq!(a.inventory.cursor, None);
    assert_eq!(w.get_block(CELL), Some(Block::ANVIL));
    a.set_mode(GameMode::Creative);
    a.take_work_result(station, Take::Cursor, &mut w, &mut e).unwrap();
    assert_eq!(a.inventory.cursor.unwrap().damage, 0);
    assert_eq!(a.work[1], Some(Stack::new(Item::DIAMOND, 3)));
    assert_eq!(a.vitals.xp.level, 50);
    assert_eq!(w.get_block(CELL), Some(Block::ANVIL));

    a.set_mode(GameMode::Adventure);
    a.inventory.cursor = None;
    a.work = [Some(sword(Tier::Diamond)), Some(sword(Tier::Diamond)), None];
    assert!(a.set_anvil_name("Kept"));
    a.take_work_result(station, Take::Cursor, &mut w, &mut e).unwrap();
    assert_eq!(a.inventory.cursor.unwrap().display_name(), "Kept");
    assert_eq!(a.vitals.xp.level, 49);
    assert_eq!(a.work[1], Some(sword(Tier::Diamond)), "a rename alone leaves the spare");
    a.work[0] = Some(sword(Tier::Diamond));
    assert_eq!(a.anvil_name(), None);
    assert!(a.repair_preview(station).is_none());

    // The CLI has a separate menu-independent source. A stale compatibility
    // flag must not turn a survival rename into a free creative operation.
    a.creative = true;
    a.inventory.slots[0] = Some(one(Item::STICK));
    let inputs = a.work;
    act(&mut a, "anvil name Handle", &mut w, &mut e).unwrap();
    assert_eq!(a.inventory.get(0).unwrap().display_name(), "Handle");
    assert_eq!(a.vitals.xp.level, 48);
    assert_eq!(a.work, inputs);
    assert_eq!(a.inventory.cursor.unwrap().display_name(), "Kept");
}

#[test]
fn open_screens_recheck_actor_reach_and_block_after_the_preview() {
    let mut w = world();
    let mut e = Entities::new(SEED);
    for (block, station, inputs, command) in [
        (Block::ANVIL, Workstation::Anvil(CELL), [Some(worn()), Some(one(Item::DIAMOND)), None], "anvil 2"),
        (Block::GRINDSTONE, Workstation::Grindstone(CELL), [Some(worn()), None, None], "grindstone"),
        (
            Block::SMITHING_TABLE,
            Workstation::Smithing(CELL),
            [Some(one(Item::NETHERITE_UPGRADE)), Some(worn()), Some(one(Item::NETHERITE_INGOT))],
            "smithing",
        ),
    ] {
        let mut a = Agent::new(FEET);
        a.vitals.xp.add_levels(5);
        a.work = inputs;
        a.inventory.slots[..3].copy_from_slice(&inputs);
        if block == Block::SMITHING_TABLE {
            a.selected = 1;
        }
        w.set_block(CELL, block);
        assert!(a.repair_preview(station).is_some() || a.smithing_preview().is_some());
        let before = a.inventory.clone();
        for invalid in 0..4 {
            a.player.pos = FEET;
            a.set_mode(GameMode::Survival);
            a.vitals.death = None;
            w.set_block(CELL, block);
            match invalid {
                0 => {
                    w.set_block(CELL, Block::STONE);
                }
                1 => a.player.pos.x = 1.5, // exactly 8.5 from the cell
                2 => a.set_mode(GameMode::Spectator),
                _ => a.vitals.death = Some("fell".into()),
            }
            assert!(
                a.take_work_result(station, Take::QuickMove, &mut w, &mut e).is_err(),
                "{station:?}, case {invalid}"
            );
            assert!(act(&mut a, command, &mut w, &mut e).is_err());
            assert_eq!(a.inventory, before);
            assert_eq!(a.work, inputs);
            assert_eq!(a.vitals.xp.level, 5);
            assert_eq!(xp(&e), 0);
        }
        a.vitals.death = None;
        a.player.pos.x = 2.0; // open screen range only
        assert!(act(&mut a, command, &mut w, &mut e).is_err());
        a.take_work_result(station, Take::Cursor, &mut w, &mut e).unwrap();
        assert!(a.inventory.cursor.is_some());
        assert_eq!(a.work, [None; 3]);
        e.orbs.clear();
    }
}

#[test]
fn a_partial_fit_never_buys_a_partial_result_or_spends_a_payment() {
    let mut w = world();
    let mut e = Entities::new(SEED);
    let id = merchant(&mut e);
    let mut a = Agent::new(FEET);
    a.id = PLAYER;
    a.inventory.slots.fill(Some(Stack::new(Block::STONE, 64)));
    a.inventory.slots[0] = Some(Stack::new(Item::BREAD, 59));
    a.inventory.slots[1] = Some(Stack::new(Item::EMERALD, 5));
    a.inventory.slots[2] = Some(Stack::new(Item::BOOK, 2));
    a.inventory.cursor = Some(Stack::new(Item::BREAD, 59));
    a.work = [Some(Stack::new(Item::BOOK, 2)), Some(Stack::new(Item::EMERALD, 8)), None];
    let (items, pay) = (a.inventory.clone(), a.work);
    assert!(act(&mut a, "trade 3", &mut w, &mut e).is_err());
    a.take_trade_result(&mut w, &mut e, id, Take::Cursor);
    a.take_trade_result(&mut w, &mut e, id, Take::QuickMove);
    assert_eq!(a.work, pay);
    assert_eq!(a.inventory, items);
    assert_eq!(villager(&e, id).offers[2].unwrap().uses, 0);
    assert_eq!(a.stats.get(Custom::TradedWithVillager), 0);
    assert_eq!(xp(&e), 0);
    a.inventory.slots[0] = Some(Stack::new(Item::BREAD, 57));
    a.take_trade_result(&mut w, &mut e, id, Take::QuickMove);
    // Space for a single result, with one space left over. Stop before
    // paying for the second result, even though we can afford it.
    assert_eq!(a.inventory.get(0), Some(Stack::new(Item::BREAD, 63)));
    assert_eq!(a.work, [Some(one(Item::BOOK)), Some(Stack::new(Item::EMERALD, 4)), None]);
    assert_eq!(villager(&e, id).offers[2].unwrap().uses, 1);
    assert_eq!(a.stats.get(Custom::TradedWithVillager), 1);
    assert_eq!(crafted(&a.stats, Item::BREAD), 6);
    assert!((3..=6).contains(&xp(&e)));
    assert!(e.orbs.iter().all(|orb| orb.pos == MERCHANT + DVec3::Y * 0.5));
    // The one-shot command can use a slot its payment frees. Its work
    // slots and cursor stay untouched.
    a.inventory.slots[2] = Some(one(Item::BOOK));
    let pay = a.work;
    act(&mut a, "trade 3", &mut w, &mut e).unwrap();
    assert_eq!(a.work, pay);
    assert_eq!(a.inventory.cursor, items.cursor);
    assert_eq!(a.inventory.get(0), Some(Stack::new(Item::BREAD, 64)));
    assert_eq!(a.inventory.get(1), Some(one(Item::EMERALD)));
    assert_eq!(a.inventory.get(2), Some(Stack::new(Item::BREAD, 5)));
    assert_eq!(villager(&e, id).offers[2].unwrap().uses, 2);
    assert_eq!(a.stats.get(Custom::TradedWithVillager), 2);
    assert_eq!(crafted(&a.stats, Item::BREAD), 12);
}

#[test]
fn opening_and_buying_respect_another_customers_screen() {
    let mut w = world();
    let mut e = Entities::new(SEED);
    let id = merchant(&mut e);
    let mut a = Agent::new(FEET);
    a.id = PLAYER;
    let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
    e.mobs.last_mut().unwrap().villager.as_mut().unwrap().set_customer(Some(PlayerId::HOST));
    assert!(a.use_held(0, &mut w, &mut e, &ctx).unwrap().is_none());
    assert!(act(&mut a, "trade", &mut w, &mut e).is_err());
    assert_eq!(villager(&e, id).customer, Some(PlayerId::HOST));
    assert_eq!(a.stats.get(Custom::TalkedToVillager), 0);
    e.mobs.last_mut().unwrap().villager.as_mut().unwrap().set_customer(None);
    let opened = a.use_held(0, &mut w, &mut e, &ctx).unwrap().unwrap();
    assert!(matches!(opened.used, Used::OpenMerchant(i) if i == id));
    assert_eq!(a.stats.get(Custom::TalkedToVillager), 1);
    assert!(a.execute(Command::Trade(Some(usize::MAX)), &mut w, &mut e, &[]).is_err());
    assert_eq!(villager(&e, id).offers[2].unwrap().uses, 0);
}

#[test]
fn a_command_buys_with_two_real_payment_stacks() {
    let mut w = world();
    let mut e = Entities::new(SEED);
    let id = merchant(&mut e);
    let mut a = Agent::new(FEET);
    a.id = PLAYER;
    let named = Stack::new(Item::EMERALD, 2).with_name("Keepsake").unwrap();
    a.inventory.slots[0] = Some(named);
    a.inventory.slots[1] = Some(Stack::new(Item::EMERALD, 2));
    a.inventory.slots[2] = Some(one(Item::BOOK));
    let before = a.inventory.clone();
    assert!(act(&mut a, "trade 3", &mut w, &mut e).is_err());
    assert_eq!(a.inventory, before);
    assert_eq!(villager(&e, id).offers[2].unwrap().uses, 0);
    assert_eq!(xp(&e), 0);
    a.inventory.slots[10] = Some(Stack::new(Item::EMERALD, 3));
    act(&mut a, "trade 3", &mut w, &mut e).unwrap();
    assert_eq!(a.inventory.get(0), Some(named));
    assert_eq!(a.inventory.get(1), Some(Stack::new(Item::BREAD, 6)));
    assert_eq!(a.inventory.get(2), None);
    assert_eq!(a.inventory.get(10), Some(one(Item::EMERALD)));
    assert_eq!(villager(&e, id).offers[2].unwrap().uses, 1);
}

#[test]
fn a_trade_is_the_actors_current_reachable_offer_only() {
    let mut w = world();
    let mut e = Entities::new(SEED);
    let id = merchant(&mut e);
    let mut a = Agent::new(FEET);
    a.id = PLAYER;
    a.inventory.slots[1] = Some(Stack::new(Item::EMERALD, 4));
    a.inventory.slots[2] = Some(one(Item::BOOK));
    a.work = [a.inventory.get(1), a.inventory.get(2), None];
    a.work_choice = Some(2);
    assert!(a.trade_preview(villager(&e, id)).1.is_some());
    let (items, pay) = (a.inventory.clone(), a.work);
    let offer = villager(&e, id).offers[2].unwrap();
    for invalid in 0..6 {
        let m = e.mobs.last_mut().unwrap();
        let v = m.villager.as_mut().unwrap();
        m.pos = MERCHANT;
        v.set_customer(None);
        v.sleeping = false;
        v.offers[2] = Some(offer);
        v.offers[3] = None;
        match invalid {
            0 => v.set_customer(Some(PlayerId::HOST)),
            1 => m.pos.x += 10.0,
            2 => v.sleeping = true,
            3 => v.offers[2].as_mut().unwrap().uses = offer.max_uses,
            4 => v.offers[2].as_mut().unwrap().cost.count = 9,
            _ => v.offers.swap(2, 3), // the selected offer has gone
        }
        let offers = v.offers;
        a.take_trade_result(&mut w, &mut e, id, Take::Cursor);
        assert!(act(&mut a, "trade 3", &mut w, &mut e).is_err());
        assert_eq!(a.inventory, items);
        assert_eq!(a.work, pay);
        assert_eq!(villager(&e, id).offers, offers);
        assert_eq!(a.stats.get(Custom::TradedWithVillager), 0);
        assert_eq!(xp(&e), 0);
    }
    let m = e.mobs.last_mut().unwrap();
    m.pos = FEET + DVec3::X * 5.0;
    let v = m.villager.as_mut().unwrap();
    v.offers.swap(2, 3);
    v.set_customer(Some(PLAYER));
    assert!(act(&mut a, "trade 3", &mut w, &mut e).is_err(), "outside the initial entity reach");
    a.take_trade_result(&mut w, &mut e, id, Take::Cursor);
    assert_eq!(a.inventory.cursor, Some(offer.output));
    assert_eq!(a.work, [None; 3]);
    assert_eq!(villager(&e, id).reputation_of(PLAYER), 2);
    assert_eq!(villager(&e, id).reputation_of(PlayerId::HOST), 0);
    assert_eq!(a.stats.get(Custom::TradedWithVillager), 1);
}

/// Put the same four completed transactions through each adapter. Save the
/// normal player properties and level entities, then reload them in a
/// different process (in particular names and XP orbs cross that boundary).
#[test]
fn workstation_results_and_costs_survive_a_process_restart() {
    const DIR: &str = "VC_WORKSTATION_RESTART_DIR";
    let Ok(dir) = std::env::var(DIR) else {
        for path in ["command", "menu"] {
            let dir = std::env::temp_dir().join(format!("vc-work-{path}-{}", std::process::id()));
            for phase in [path, "read"] {
                let output = std::process::Command::new(std::env::current_exe().unwrap())
                    .args(["--exact", "workstation_results_and_costs_survive_a_process_restart", "--nocapture"])
                    .env(DIR, &dir)
                    .env("VC_WORKSTATION_PHASE", phase)
                    .output()
                    .unwrap();
                assert!(
                    output.status.success(),
                    "{path} {phase}: {}\n{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                );
            }
            std::fs::remove_dir_all(dir).unwrap();
        }
        return;
    };
    let phase = std::env::var("VC_WORKSTATION_PHASE").unwrap();
    let storage = Storage::new(dir);
    let _lock = storage.lock().unwrap();
    let mut w = world();
    let mut e = Entities::new(SEED);
    let mut a = Agent::new(FEET);
    a.id = PLAYER;
    if phase == "read" {
        let saved = storage.load_level().unwrap();
        a.inventory = Inventory::deserialize(&saved.props["inventory"]).unwrap();
        a.vitals.xp = Experience::parse(&saved.props["xp"]).unwrap();
        a.stats = Stats::parse(&saved.props["stats"]);
        a.recipe_book = RecipeBook::deserialize(&saved.props["recipe_book"]);
        e.load_props(&saved.props);
    } else {
        a.vitals.xp.add_levels(12);
        a.inventory.slots[..6].copy_from_slice(&[
            Some(worn()),
            Some(Stack::new(Item::DIAMOND, 4)),
            Some(one(Item::NETHERITE_UPGRADE)),
            Some(one(Item::NETHERITE_INGOT)),
            Some(Stack::new(Item::EMERALD, 4)),
            Some(one(Item::BOOK)),
        ]);
        for (block, station, cmd, sources) in [
            (Block::ANVIL, Workstation::Anvil(CELL), "anvil 2", [Some(0), Some(1), None]),
            (Block::ANVIL, Workstation::Anvil(CELL), "anvil name Voyage", [Some(0), None, None]),
            (Block::GRINDSTONE, Workstation::Grindstone(CELL), "grindstone", [Some(0), None, None]),
            (Block::SMITHING_TABLE, Workstation::Smithing(CELL), "smithing", [Some(2), Some(0), Some(3)]),
        ] {
            w.set_block(CELL, block);
            if phase == "command" {
                act(&mut a, cmd, &mut w, &mut e).unwrap();
            } else {
                for (i, slot) in sources.into_iter().enumerate() {
                    if let Some(j) = slot {
                        a.inventory.click(j, false);
                        a.click_work_input(station, i, false);
                    }
                }
                if cmd == "anvil name Voyage" {
                    assert!(a.set_anvil_name("Voyage"));
                }
                a.take_work_result(station, Take::Cursor, &mut w, &mut e).unwrap();
                a.inventory.click(0, false);
                for i in 0..3 {
                    a.return_work_input(i);
                }
            }
        }
        assert_eq!(xp(&e), 1, "Sharpness I pays one orb exactly once");
        assert_eq!(e.orbs[0].pos, CELL.as_dvec3() + DVec3::splat(0.5));
        assert!(w.xp_drops.is_empty());
        let id = merchant(&mut e);
        if phase == "command" {
            act(&mut a, "trade 3", &mut w, &mut e).unwrap();
        } else {
            a.select_trade(&mut w, &mut e, id, 2);
            a.take_trade_result(&mut w, &mut e, id, Take::QuickMove);
        }
        assert_eq!(a.work, [None; 3]);
        let mut level = LevelInfo {
            seed: SEED,
            player: Some((FEET, 0., 0.)),
            props: [
                ("inventory".into(), a.inventory.serialize()),
                ("xp".into(), a.vitals.xp.serialize()),
                ("stats".into(), a.stats.serialize()),
                ("recipe_book".into(), a.recipe_book.serialize()),
            ]
            .into_iter()
            .collect(),
        };
        e.save_props(&mut level.props);
        storage.save(&level, &w.modified_chunks()).unwrap();
    }
    check_completed(&a.session, &e);
}

fn check_completed(player: &PlayerSession, e: &Entities) {
    let inv = &player.inventory;
    assert_eq!(inv.get(0), Some(sword(Tier::Netherite).with_name("Voyage").unwrap()));
    assert_eq!(inv.slots.iter().flatten().count(), 3);
    assert!(inv.slots.contains(&Some(Stack::new(Item::DIAMOND, 2))));
    assert!(inv.slots.contains(&Some(Stack::new(Item::BREAD, 6))));
    assert_eq!(inv.cursor, None);
    assert_eq!(player.vitals.xp.level, 8); // two material repairs, then a rename with one prior use
    assert_eq!(player.stats.get(Custom::TradedWithVillager), 1);
    assert_eq!(crafted(&player.stats, sword(Tier::Netherite).item), 1);
    assert!(player.recipe_book.knows(RecipeId::from_name("netherite_sword_smithing").unwrap()));
    assert_eq!(crafted(&player.stats, Item::BREAD), 6);
    let v = e.mobs.iter().find_map(|m| m.villager.as_ref()).unwrap();
    assert_eq!(v.offers[2].unwrap().uses, 1);
    assert_eq!(v.xp, 2);
    assert_eq!(v.reputation_of(PLAYER), 2);
    assert_eq!(v.reputation_of(PlayerId::HOST), 0);
    assert!((4..=7).contains(&xp(e)));
    assert!(e.items.is_empty());
}
