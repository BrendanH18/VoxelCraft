//! Trader llamas against Java 26.4.1's `TraderLlama`, `WanderingTrader`
//! and `Leashable`.
use super::*;
use crate::entity::leash::Leash;
use crate::entity::{Ctx, PlayerId, Target};
use crate::inventory::StackName;
use crate::physics::test_util::Grid;
use crate::simulation::lighting::SpawnLight;
use crate::world::terrain::Dimension;
use glam::DVec3;

fn ctx(players: Vec<Target>) -> Ctx {
    Ctx {
        players,
        daylight: 1.0,
        spawn_light: SpawnLight::DAY,
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    }
}

/// A merchant, mob 0, and the grown llama it leads, mob 1, on y = 0.
fn caravan() -> Entities {
    let mut e = Entities::new(11);
    e.spawn(MobKind::WanderingTrader, DVec3::new(0.5, 0.0, 0.5));
    e.spawn(MobKind::TraderLlama, DVec3::new(2.5, 0.0, 0.5));
    let id = e.mobs[0].villager.as_ref().unwrap().id;
    e.mobs[1].baby = false;
    e.mobs[1].trader.as_mut().unwrap().leader = id;
    run(&mut e, 1);
    assert!(e.mobs[1].led_by_trader());
    e
}

fn run(e: &mut Entities, ticks: usize) {
    let host = Target::new(PlayerId::HOST, DVec3::new(1.5, 0.0, 3.5), false);
    for _ in 0..ticks {
        e.update(0.05, &Grid::flat(0), &ctx(vec![host]));
    }
}

fn leads(e: &Entities) -> u32 {
    e.items.iter().filter(|i| i.stack.item == Item::LEAD).map(|i| u32::from(i.stack.count)).sum()
}

/// `Leashable.tickLeash`: a led mob that dies drops the lead, whoever holds
/// it, under `entity_drops`.
#[test]
fn a_llama_that_dies_drops_its_merchants_lead() {
    for drops in [true, false] {
        let mut e = caravan();
        e.entity_drops = drops;
        e.mobs[1].damage(1000.0, None, &mut Rng::new(1));
        run(&mut e, 40);
        assert_eq!((e.count(MobKind::WanderingTrader), e.count(MobKind::TraderLlama)), (1, 0));
        assert_eq!(leads(&e), u32::from(drops));
    }
}

/// `TraderLlama.maybeDespawn` goes a tick before the merchant does and
/// takes the lead with it. A llama that stays (here by its name tag) loses
/// its holder instead, and `tickLeash` drops the lead.
#[test]
fn a_kept_llamas_lead_falls_when_the_merchants_time_is_up() {
    for named in [true, false] {
        let mut e = caravan();
        if named {
            let tag = Stack { name: StackName::new("Dolly").unwrap(), ..Stack::new(Item::NAME_TAG, 1) };
            assert_eq!(e.use_lead_or_name(1, Some(tag), PlayerId::HOST, false), Some(true));
        }
        e.mobs[0].trader.as_mut().unwrap().despawn = 0.25;
        run(&mut e, 20);
        assert_eq!(e.count(MobKind::WanderingTrader), 0);
        assert_eq!(e.count(MobKind::TraderLlama), usize::from(named));
        assert_eq!(leads(&e), u32::from(named));
        assert!(e.mobs.iter().all(|m| m.leash_pos.is_none()));
    }
}

/// A merchant killed beside its llama lets go of it, and the llama goes
/// when its own time is up.
#[test]
fn a_dead_merchants_llama_waits_out_its_time() {
    let mut e = caravan();
    e.mobs[0].trader.as_mut().unwrap().despawn = 5.0;
    run(&mut e, 1);
    e.mobs[0].damage(1000.0, None, &mut Rng::new(1));
    run(&mut e, 40);
    assert_eq!((e.count(MobKind::WanderingTrader), e.count(MobKind::TraderLlama), leads(&e)), (0, 1, 1));
    run(&mut e, 80);
    assert_eq!((e.count(MobKind::TraderLlama), leads(&e)), (0, 1));
}

/// `Entity.interact` with a lead takes the llama from the merchant, whose
/// lead falls. On the player's lead its time stands still; off it, it runs
/// on, and shears free it for nobody.
#[test]
fn a_players_lead_takes_a_llama_until_it_is_let_go() {
    let mut e = caravan();
    e.mobs[0].trader.as_mut().unwrap().despawn = 3.0;
    run(&mut e, 1);
    assert_eq!(e.use_lead_or_name(1, Some(Stack::new(Item::LEAD, 1)), PlayerId::HOST, false), Some(true));
    assert_eq!((e.mobs[1].leash, leads(&e)), (Some(Leash::Player(PlayerId::HOST)), 1));
    run(&mut e, 100);
    assert_eq!((e.count(MobKind::WanderingTrader), e.count(MobKind::TraderLlama)), (0, 1));
    let llama = e.mobs.iter().position(|m| m.kind == MobKind::TraderLlama).unwrap();
    assert!(!e.mobs[llama].led_by_trader() && !e.mobs[llama].persistent);
    assert!(e.shear_leashes(llama, Some(PlayerId::HOST)));
    assert_eq!(leads(&e), 2);
    run(&mut e, 70);
    assert_eq!(e.count(MobKind::TraderLlama), 0);

    // Shears on the merchant's end cut its leads too.
    let mut e = caravan();
    assert!(e.shear_leashes(0, Some(PlayerId::HOST)));
    assert_eq!(leads(&e), 1);
    run(&mut e, 5);
    assert!(!e.mobs[1].led_by_trader());
}

/// `Mob.startRiding` drops the lead, the merchant's as well.
#[test]
fn a_llama_that_boards_a_boat_leaves_its_lead_behind() {
    use crate::entity::minecart::CartKind;
    let generator = std::sync::Arc::new(crate::world::terrain::Generator::new(42));
    let mut w = crate::world::World::new_headless(generator, Default::default(), 2);
    w.load_test_column(glam::IVec2::ZERO, 0);
    let mut e = caravan();
    e.mobs[0].pos = DVec3::new(3.5, 1.0, 3.5);
    e.mobs[1].pos = DVec3::new(8.5, 1.0, 8.5);
    let boat = e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, DVec3::new(8.5, 1.0, 8.5));
    e.tick_minecarts(&mut w, &[]);
    assert_eq!(e.mobs[1].riding, Some(boat));
    assert_eq!(leads(&e), 1);
    assert!(!e.mobs[1].led_by_trader());
}

/// `Leashable.closeRangeLeashBehaviour`: it walks after its merchant,
/// though it is a mount now.
#[test]
fn a_llama_walks_after_its_merchant() {
    let mut e = caravan();
    e.mobs[0].pos.x = 11.5;
    let mut nearest = f64::MAX;
    for _ in 0..100 {
        run(&mut e, 1);
        nearest = nearest.min((e.mobs[1].pos - e.mobs[0].pos).length());
    }
    assert!(nearest < 3.0, "{nearest}");
}

/// A record written before v1.14, when a trader llama had no coat, strength
/// or temper: it opens as the game drew it then and is written back as it
/// was.
#[test]
fn an_older_record_opens_and_saves_back_the_same() {
    let old = json!({
        "identity": {"name": null, "leash": null}, "kind": "trader llama", "p": [2.5, 64.0, 0.5], "yaw": 0.5,
        "health": 17.0, "effects": "", "built": false, "anger": 0.0, "anger_player": null,
        "trader": [900.25, false, 0.0, 3, [1.5, 64.0, 2.5], 0.0, null],
    });
    let text = json!({"clock": "game", "trader_spawner": [1200.0, 25], "next": 4, "mobs": [old], "births": []});
    let mut e = Entities::new(1);
    e.load_villagers(&text.to_string());
    let m = &e.mobs[0];
    let s = m.mount.as_ref().unwrap();
    assert_eq!((s.variant, s.strength, s.tame, s.chest, s.temper), (0, 1, false, false, 0));
    assert_eq!((m.health, m.is_baby(), m.persistent), (17.0, false, false));
    let back: Value = serde_json::from_str(&e.villagers_to_string()).unwrap();
    assert_eq!(back["mobs"][0], old);
}

/// `Llama.makeNewLlama`: a calf of the courting parent's kind. A trader
/// llama's isn't persistent either: it goes when its time is up unless
/// somebody tames it.
#[test]
fn a_trader_llamas_calf_is_wild_and_goes_in_time() {
    let mut e = caravan();
    e.spawn(MobKind::Llama, DVec3::new(4.5, 0.0, 0.5));
    let calf = e.animal_child(1, 2);
    assert_eq!(calf.kind, MobKind::TraderLlama);
    assert!(calf.is_baby() && !calf.mount.as_ref().unwrap().tame && !calf.persistent);
    assert!(calf.trader.is_some(), "`DespawnDelay` 47999");
    let calf = e.animal_child(2, 1);
    assert_eq!(calf.kind, MobKind::Llama);
    assert!(calf.persistent && calf.trader.is_none());
}

/// `AbstractChestedHorse.dropEquipment` and `Llama`'s decor slot.
#[test]
fn a_loaded_trader_llama_drops_what_it_carried() {
    let mut e = caravan();
    let carpet = Item::from_name("blue_carpet").unwrap();
    let s = e.mobs[1].mount.as_mut().unwrap();
    (s.tame, s.chest) = (true, true);
    s.slots[1] = Some(Stack::new(carpet, 1));
    s.slots[2] = Some(Stack::new(Item::DIAMOND, 7));
    e.mobs[1].damage(1000.0, None, &mut Rng::new(1));
    run(&mut e, 40);
    let count = |item: Item| e.items.iter().filter(|i| i.stack.item == item).map(|i| u32::from(i.stack.count)).sum();
    let got: [u32; 4] =
        [carpet, Item::DIAMOND, Item::from_block(crate::world::block::Block::CHEST), Item::LEAD].map(count);
    assert_eq!(got, [1, 7, 1, 1]);
}
