//! R14 (PRO-01): a progression path through a real save and a process
//! restart. The writer builds the late-game state a no-cheat run reaches
//! (enchanted, renamed and upgraded gear, elytra, eyes of ender, the Nether
//! star and a full Diamond beacon giving Haste II, thirty levels, the End's
//! dragon killed once) and saves it through `Storage` as the game does (the
//! level props `inventory`, `ender_chest`, `xp`, `effects`, `beacons` and
//! `dragon`, and the modified chunks); a second process loads it and checks
//! every piece, then runs the beacon to see its powers come back.
use glam::{DVec3, IVec2, IVec3};
use std::{collections::BTreeMap, process::Command, sync::Arc};
use voxelcraft::{
    enchant::Enchantment,
    entity::{Entities, dragon::Fight},
    inventory::{Inventory, Stack, StackName},
    item::{ArmorMaterial, ArmorPiece, Item, Tier, ToolKind},
    potion::Potion,
    simulation::{effects::Effects, experience::Experience},
    world::{
        World,
        beacon::{BEACON, Event},
        storage::{LevelInfo, Storage},
        terrain::{Dimension, Generator},
    },
};

const BEACON_AT: IVec3 = IVec3::new(8, 40, 8);
const SEED: u64 = 14;

#[test]
fn a_late_game_progression_survives_a_save_and_a_process_restart() {
    let path = std::env::temp_dir().join(format!(
        "voxelcraft-progression-save-{}-{}",
        std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
    ));
    for phase in ["write", "read"] {
        let result = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "progression_worker", "--nocapture"])
            .env("VOXELCRAFT_PROGRESSION_DIR", &path)
            .env("VOXELCRAFT_PROGRESSION_PHASE", phase)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{phase}: {}\n{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
    }
    std::fs::remove_dir_all(path).unwrap();
}

fn enchanted(item: Item, enchants: &[(Enchantment, u8)]) -> Stack {
    let mut s = Stack::new(item, 1);
    for &(e, level) in enchants {
        s.enchants.set(e, level);
    }
    s
}

/// The carried late-game kit, slot by slot.
fn kit() -> Inventory {
    let mut inv = Inventory::default();
    let mut sword = enchanted(
        Item::tool(ToolKind::Sword, Tier::Netherite),
        &[(Enchantment::Sharpness, 5), (Enchantment::Looting, 3), (Enchantment::Mending, 1)],
    );
    sword.name = StackName::new("Dragonslayer").unwrap();
    sword.repair_cost = 3;
    sword.damage = 120;
    inv.slots[0] = Some(sword);
    let mut bow = enchanted(Item::BOW, &[(Enchantment::Power, 5), (Enchantment::Infinity, 1)]);
    bow.damage = 7;
    inv.slots[1] = Some(bow);
    inv.slots[2] = Some(Stack::new(Item::EYE_OF_ENDER, 12));
    inv.slots[3] = Some(Stack::new(Item::ENDER_PEARL, 16));
    inv.slots[4] = Some(Stack::new(voxelcraft::entity::wither::NETHER_STAR, 1));
    inv.slots[5] = Some(Stack::new(Item::from_block(BEACON), 1));
    inv.slots[6] = Some(Stack::new(voxelcraft::content::fireworks::FIREWORK_ROCKET, 64));
    inv.slots[7] = Some(Stack::new(Item::splash_potion(Potion::WATER), 1));
    inv.slots[8] = Some(Stack::new(Item::TOTEM_OF_UNDYING, 1));
    inv.slots[9] = Some(Stack::new(Item::potion(Potion::from_id("fire_resistance").unwrap()), 1));
    inv.slots[10] = Some(Stack::new(Item::BLAZE_ROD, 5));
    let mut elytra =
        enchanted(voxelcraft::content::elytra::ELYTRA, &[(Enchantment::Unbreaking, 3), (Enchantment::Mending, 1)]);
    elytra.damage = 300;
    inv.armor[1] = Some(elytra);
    inv.armor[0] = Some(enchanted(
        Item::armor(ArmorPiece::Helmet, ArmorMaterial::Netherite),
        &[(Enchantment::Protection, 4), (Enchantment::Respiration, 3)],
    ));
    inv.armor[2] =
        Some(enchanted(Item::armor(ArmorPiece::Leggings, ArmorMaterial::Diamond), &[(Enchantment::Protection, 4)]));
    inv.armor[3] = Some(enchanted(
        Item::armor(ArmorPiece::Boots, ArmorMaterial::Iron),
        &[(Enchantment::SoulSpeed, 3), (Enchantment::FeatherFalling, 4)],
    ));
    inv
}

fn pyramid(w: &mut World) {
    for step in 1..=4 {
        for x in -step..=step {
            for z in -step..=step {
                w.set_block(BEACON_AT + IVec3::new(x, -step, z), voxelcraft::world::stone_blocks::DIAMOND_BLOCK);
            }
        }
    }
    w.set_block(BEACON_AT, BEACON);
}

#[test]
fn progression_worker() {
    let Ok(path) = std::env::var("VOXELCRAFT_PROGRESSION_DIR") else {
        return;
    };
    let storage = Storage::new(&path);
    let _lock = storage.lock().unwrap();
    let generator = Arc::new(Generator::new(SEED));
    let end = Generator::for_dimension(SEED, Dimension::End);
    let end = end.end().unwrap();
    let write = std::env::var("VOXELCRAFT_PROGRESSION_PHASE").unwrap() == "write";
    // The reader starts from the saved chunks, as loading a world does;
    // the column's other chunks are the flat test column.
    let saved = if write { Default::default() } else { storage.load_chunks().unwrap() };
    let mut w = World::new_headless(Arc::clone(&generator), saved, 2);
    w.load_test_column(IVec2::ZERO, 0);
    if write {
        pyramid(&mut w);
        for t in 1..=400 {
            w.tick_beacons(t);
        }
        assert_eq!(w.beacon_levels(BEACON_AT), 4);
        assert!(w.set_beacon_powers(
            BEACON_AT,
            Some(voxelcraft::simulation::effects::Effect::Haste),
            Some(voxelcraft::simulation::effects::Effect::Haste)
        ));
        let mut effects = Effects::default();
        effects.add(voxelcraft::simulation::effects::Effect::Haste, 1, 340);
        let mut ender = Inventory::default();
        ender.slots[0] = Some(Stack::new(Item::DIAMOND, 64));
        ender.slots[1] = Some(Stack::new(Item::NETHERITE_INGOT, 4));
        let xp = Experience::restore(30, 50, 1395);
        let entities = Entities::new(14);
        let mut fight = Fight::new(end);
        fight.previously_killed = true;
        let props: BTreeMap<String, String> = [
            ("inventory", kit().serialize()),
            ("ender_chest", ender.serialize()),
            ("xp", xp.serialize()),
            ("effects", effects.serialize()),
            ("beacons", w.beacons_to_string()),
            ("dragon", fight.serialize(&entities.crystals)),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        let player = Some((DVec3::new(8.5, 41.0, 12.5), 0.5, 0.0));
        storage.save(&LevelInfo { seed: SEED, player, props }, &w.modified_chunks()).unwrap();
    } else {
        let level = storage.load_level().unwrap();
        assert_eq!(level.seed, SEED);
        assert_eq!(level.player.unwrap().0, DVec3::new(8.5, 41.0, 12.5));
        assert_eq!(w.get_block(BEACON_AT), Some(BEACON));
        assert_eq!(w.get_block(BEACON_AT - IVec3::new(4, 4, 4)), Some(voxelcraft::world::stone_blocks::DIAMOND_BLOCK));
        // The kit comes back stack for stack: enchantments, names, repair
        // cost, wear, potions and counts.
        let inventory = Inventory::deserialize(&level.props["inventory"]).unwrap();
        let expected = kit();
        for (i, (got, want)) in inventory.slots.iter().zip(&expected.slots).enumerate() {
            assert_eq!(got, want, "slot {i}");
        }
        assert_eq!(inventory.armor, expected.armor);
        assert_eq!(inventory.slots[0].unwrap().name.as_str(), Some("Dragonslayer"));
        let ender = Inventory::deserialize(&level.props["ender_chest"]).unwrap();
        assert_eq!(ender.slots[1], Some(Stack::new(Item::NETHERITE_INGOT, 4)));
        let xp = Experience::parse(&level.props["xp"]).unwrap();
        assert_eq!((xp.level, xp.points, xp.total), (30, 50, 1395));
        let effects = Effects::deserialize(&level.props["effects"]);
        assert!(effects.has(voxelcraft::simulation::effects::Effect::Haste));
        let fight = Fight::load(end, level.props.get("dragon").map(String::as_str));
        assert!(fight.previously_killed, "the dragon stays killed");
        // The beacon keeps its pyramid and powers and pulses Haste II again.
        w.load_beacons(&level.props["beacons"]);
        let b = w.beacon(BEACON_AT).unwrap();
        assert_eq!(
            (b.levels, b.primary, b.secondary),
            (
                4,
                Some(voxelcraft::simulation::effects::Effect::Haste),
                Some(voxelcraft::simulation::effects::Effect::Haste)
            )
        );
        let mut powers = Vec::new();
        for t in 1..=160 {
            w.tick_beacons(t);
            powers.extend(w.take_beacon_events().into_iter().filter(|e| matches!(e, Event::Powers { .. })));
        }
        assert!(
            powers.iter().any(|e| matches!(e, Event::Powers { levels: 4, amplifier: 1, .. })),
            "Haste II from a level-4 pyramid: {powers:?}"
        );
    }
}
