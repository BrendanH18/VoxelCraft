use super::*;
use crate::enchant::{Enchantment, Enchants};
use crate::entity::{Entities, PlayerId, holder::Uuid, model};
use crate::inventory::components::{Payload, dyed_color, with_dyed_color};
use crate::item::{Tier, ToolKind};
use crate::lan::{MAX_FRAME, Packet};
use glam::{DVec3, Vec3};

fn mob(kind: MobKind) -> Mob {
    Mob::new(kind, DVec3::ZERO, 0.0)
}

fn mesh(m: &Mob) -> model::EntityMesh {
    let mut mesh = model::EntityMesh::default();
    assert_eq!(model::build(std::slice::from_ref(m), DVec3::NEG_X * 8.0, Vec3::X, 100.0, 0.5, &mut mesh), 1);
    assert!(!mesh.skinned().is_empty());
    mesh
}

/// Send the actual State fields through the frame codec. Compare both the
/// GPU inputs (texture layers, tint, light and transforms) and the renderer's
/// separate item pass. Only the pose values outside the look start equal.
#[track_caller]
fn transfer(host: &Mob, guest: &mut Mob, refresh: bool) {
    let mut row = json!({});
    host.write_lan_look(&mut row, refresh);
    assert_eq!(row["look"].is_object(), refresh);
    let bytes = Packet::State(json!({"mobs":[row]})).encode().unwrap();
    assert!(bytes.len() <= MAX_FRAME + 4);
    let Packet::State(state) = Packet::decode(&bytes[4..]).unwrap() else { panic!("expected a state") };
    guest.apply_lan_look(&state["mobs"][0]);
    let (a, b) = (mesh(host), mesh(guest));
    assert_eq!(a.skinned(), b.skinned(), "{:?}", host.kind);
    assert_eq!(a.held_items().len(), b.held_items().len());
    for (a, b) in a.held_items().iter().zip(b.held_items()) {
        assert_eq!(
            (a.stack.item, a.stack.damage, a.stack.has_foil()),
            (b.stack.item, b.stack.damage, b.stack.has_foil())
        );
        assert_eq!((a.block, a.tint, a.transform), (b.block, b.tint, b.transform));
        assert_eq!((a.sky_light, a.block_light), (b.sky_light, b.block_light));
    }
}

#[test]
fn cold_coats_saddles_and_shaking_change_between_refreshes() {
    for baby in [false, true] {
        let (mut host, mut guest) = (mob(MobKind::Strider), mob(MobKind::Strider));
        for m in [&mut host, &mut guest] {
            m.baby = baby;
            m.head_yaw = 0.7;
        }
        host.sky_light = 0.0;
        host.block_light = 0.8;
        host.nether.as_mut().unwrap().cold = true;
        transfer(&host, &mut guest, true);
        let cold = mesh(&guest);
        host.nether.as_mut().unwrap().cold = false;
        transfer(&host, &mut guest, false);
        let warm = mesh(&guest);
        assert_ne!(cold.skinned()[0].skins, warm.skinned()[0].skins);
        assert_ne!(cold.skinned()[0].rows, warm.skinned()[0].rows, "the shiver stopped");
        if !baby {
            let s = host.mount.as_mut().unwrap();
            s.slots[0] = Some(Stack::new(Item::SADDLE, 1));
            s.rider = Some(PlayerId(7));
            transfer(&host, &mut guest, false);
            assert!(guest.mount.as_ref().unwrap().ridden());
            assert!(guest.mount.as_ref().unwrap().rider.is_none(), "no local seat claim");
        }
    }
    for kind in [MobKind::Piglin, MobKind::PiglinBrute, MobKind::Hoglin] {
        let (mut host, mut guest) = (mob(kind), mob(kind));
        host.nether.as_mut().unwrap().zombify = 1.25;
        transfer(&host, &mut guest, true);
        let shaking = mesh(&guest);
        host.nether.as_mut().unwrap().zombify = 0.0;
        transfer(&host, &mut guest, false);
        assert_ne!(shaking.skinned()[0].rows, mesh(&guest).skinned()[0].rows, "{kind:?}");
    }
}

#[test]
fn saved_gifts_and_horse_dyes_reach_both_render_passes_and_clear() {
    let mut world = Entities::new(9);
    let mut piglin = mob(MobKind::Piglin);
    piglin.persistent = true;
    piglin.set_nether_weapon(Weapon::GoldenSword);
    let mut gold = Stack::new(Item::tool(ToolKind::Axe, Tier::Gold), 1).with_name("Gift").unwrap();
    gold.damage = 6;
    gold.enchants = Enchants::NONE.with(Enchantment::Sharpness, 2);
    let n = piglin.nether.as_mut().unwrap();
    n.offhand = Some(gold);
    n.admire_left = 2.5;
    n.pocket.push(Stack::new(Item::CLOCK, 1));
    n.zombify = 3.0;
    let mut horse = mob(MobKind::Horse);
    let s = horse.mount.as_mut().unwrap();
    s.tame = true;
    s.variant = 4;
    s.marking = 3;
    s.slots[0] = Some(Stack::new(Item::SADDLE, 1));
    let leather = Stack::new(Item::LEATHER_HORSE_ARMOR, 1);
    s.slots[1] = Some(with_dyed_color(leather, Some([173, 83, 152])));
    world.mobs.extend([piglin, horse]);
    world.ensure_mob_ids();
    let mut loaded = Entities::new(9);
    loaded.load_nether_mobs(&world.nether_mobs_to_string());
    let host = loaded.mobs.iter_mut().find(|m| m.kind == MobKind::Piglin).unwrap();
    assert_eq!(host.nether.as_ref().unwrap().offhand, Some(gold));
    let mut guest = mob(host.kind);
    transfer(host, &mut guest, true);
    let admired = mesh(&guest);
    assert_eq!(admired.held_items().len(), 2);
    assert!(admired.held_items()[1].stack.has_foil());
    let n = guest.nether.as_ref().unwrap();
    assert!(n.is_admiring() && n.pocket.is_empty() && n.zombify > 0.0);
    assert_eq!(n.offhand.unwrap().name.as_str(), None);
    host.nether.as_mut().unwrap().offhand = None;
    transfer(host, &mut guest, false);
    assert_eq!(mesh(&guest).held_items().len(), 1);
    assert_ne!(admired.skinned(), mesh(&guest).skinned(), "the admiring pose ended");

    let host = loaded.mobs.iter_mut().find(|m| m.kind == MobKind::Horse).unwrap();
    let mut guest = mob(host.kind);
    transfer(host, &mut guest, true);
    assert!(mesh(&guest).skinned().iter().any(|b| b.color[..3] == [173, 83, 152] && b.color[3] != 0));
    for color in [Some([0; 3]), Some([255; 3]), None] {
        host.mount.as_mut().unwrap().slots[1] = Some(with_dyed_color(leather, color));
        transfer(host, &mut guest, false);
        assert_eq!(dyed_color(&guest.mount.as_ref().unwrap().slots[1].unwrap()), color);
    }
    for stack in [Some(Stack::new(Item::DIAMOND_HORSE_ARMOR, 1)), None] {
        host.mount.as_mut().unwrap().slots[1] = stack;
        transfer(host, &mut guest, false);
        assert_eq!(guest.mount.as_ref().unwrap().slots[1], stack);
    }
}

#[test]
fn reins_chests_and_short_animations_follow_the_host() {
    for kind in
        [MobKind::Horse, MobKind::Donkey, MobKind::Mule, MobKind::SkeletonHorse, MobKind::ZombieHorse, MobKind::Camel]
    {
        let (mut host, mut guest) = (mob(kind), mob(kind));
        let s = host.mount.as_mut().unwrap();
        s.slots[0] = Some(Stack::new(Item::SADDLE, 1));
        s.chest = mounts::chested(kind);
        transfer(&host, &mut guest, true);
        let unoccupied = mesh(&guest).skinned().len();
        let s = host.mount.as_mut().unwrap();
        s.passenger = Some(PlayerId(9));
        transfer(&host, &mut guest, false);
        assert!(mesh(&guest).skinned().len() > unoccupied, "reins on {kind:?}");
        let s = host.mount.as_mut().unwrap();
        s.passenger = None;
        s.chest = false;
        if mounts::rears(kind) {
            (s.stand_anim_o, s.stand_anim, s.mouth_anim, s.eat_anim) = (0.25, 0.5, 0.2, 0.1);
            host.in_water = true;
        }
        transfer(&host, &mut guest, false);
        assert!(!guest.mount.as_ref().unwrap().ridden());
    }
    let (mut host, mut guest) = (mob(MobKind::Llama), mob(MobKind::Llama));
    host.mount.as_mut().unwrap().slots[1] = Some(Stack::new(Block::carpet(crate::color::DyeColor::Green), 1));
    transfer(&host, &mut guest, true);
    host.mount.as_mut().unwrap().slots[1] = None;
    transfer(&host, &mut guest, false);
    for kind in [MobKind::Ghast, MobKind::Hoglin, MobKind::Zoglin, MobKind::Enderman] {
        let (mut host, mut guest) = (mob(kind), mob(kind));
        host.uuid = Uuid::random(23, 45);
        transfer(&host, &mut guest, true);
        assert_eq!(guest.uuid, host.uuid);
        let idle = mesh(&guest);
        match kind {
            MobKind::Ghast => host.charged = true,
            MobKind::Enderman => {
                host.swing.anim = 0.5;
                transfer(&host, &mut guest, false);
                assert_ne!(idle.skinned(), mesh(&guest).skinned());
                host.swing.anim = 0.0;
                host.carried_block = Some(Block::GRASS);
                host.ai = Ai::Chase;
            }
            _ => host.attack_anim = 0.25,
        }
        transfer(&host, &mut guest, false);
        assert_ne!(idle.skinned(), mesh(&guest).skinned());
        transfer(&mob(kind), &mut guest, false);
        assert_eq!(idle.skinned(), mesh(&guest).skinned());
        assert_eq!(guest.uuid, host.uuid, "the periodic look is cached");
    }
}

#[test]
fn piglin_hands_follow_the_actual_weapon_and_pose() {
    for kind in [MobKind::Piglin, MobKind::ZombifiedPiglin] {
        let (mut host, mut guest) = (mob(kind), mob(kind));
        if kind == MobKind::Piglin {
            host.set_nether_weapon(Weapon::GoldenSpear);
        } else {
            host.held = Some(Weapon::GoldenSpear);
        }
        host.ai = Ai::Chase;
        host.spear_use = Some(Default::default());
        transfer(&host, &mut guest, true);
        host.spear_use = None;
        host.held = Some(Weapon::None);
        host.set_nether_weapon(Weapon::None);
        transfer(&host, &mut guest, false);
        assert!(mesh(&guest).held_items().is_empty());
        host.equipment.set(Slot::MainHand, Some(Stack::new(Item::tool(ToolKind::Sword, Tier::Iron), 1)));
        transfer(&host, &mut guest, false);
        assert_eq!(guest.nether_weapon(), Weapon::Other);
        if kind == MobKind::Piglin {
            host.set_nether_weapon(Weapon::Crossbow);
            host.set_crossbow_draw(Some(12.0));
            transfer(&host, &mut guest, false);
            host.nether.as_mut().unwrap().dancing = true;
            transfer(&host, &mut guest, false);
        }
    }
}

#[test]
fn only_bounded_render_fields_cross_the_wire() {
    let mut piglin = mob(MobKind::Piglin);
    let book = Stack::new(Item::WRITABLE_BOOK, 1).with_payload(Payload::WritableBook(vec!["x".repeat(1024); 100]));
    piglin.nether.as_mut().unwrap().offhand = Some(book);
    piglin.equipment.set(Slot::MainHand, Some(book));
    let mut row = json!({});
    piglin.write_lan_look(&mut row, true);
    assert!(serde_json::to_vec(&row).unwrap().len() < 1024);
    let mut copy = mob(MobKind::Piglin);
    copy.apply_lan_look(&row);
    assert!(copy.nether.as_ref().unwrap().offhand.unwrap().payload.is_none());
    assert!(copy.main_hand().unwrap().payload.is_none());
    assert_eq!(piglin.main_hand(), Some(book));
    // The final block item really does use all sixteen bits.
    let last = Stack::new(Item(u16::MAX), 1);
    assert_eq!(read_hand(&hand(last)), Some(last));
    let mut full = Stack::new(Item::GOLD_INGOT, 64);
    full.damage = u16::MAX;
    full.enchants = Enchants(u128::MAX);
    full.entity_data = u32::MAX;
    full.trim = components::Trim::from_field("silence.netherite");
    assert!(full.trim.is_some());
    full.lodestone = Some(Lodestone { target: None });
    assert!(serde_json::to_vec(&hand(full)).unwrap().len() < 128);
    assert_eq!(read_hand(&hand(full)), Some(full));
    for invalid in [
        json!(65536),
        json!(-1),
        json!("1:1"),
        json!({}),
        json!([1, 1]),
        json!([1, 0, 0, "", 0, null, false]),
        json!([1, 255, 0, "", 0, null, false]),
        json!([1, 1, 0, "1".repeat(33), 0, null, false]),
        json!([1, 1, 0, "", 0, "bad", false]),
        json!([1, 1, 0, "", 0, null, 1]),
    ] {
        copy.apply_lan_look(&json!({"admired":invalid, "main":invalid, "converting":1}));
        assert_eq!(copy.nether.as_ref().unwrap().offhand, None);
        assert_eq!(copy.main_hand(), None);
        assert_eq!(copy.nether.as_ref().unwrap().zombify, 0.0);
    }
    let mut horse = mob(MobKind::Horse);
    for invalid in [json!([255, 256, 0]), json!([-1, 0, 0]), json!([1, 2]), json!([1, 2, 3, 4]), json!("red")] {
        horse.apply_lan_look(&json!({"armor":Item::LEATHER_HORSE_ARMOR.0, "dye":invalid}));
        assert_eq!(dyed_color(&horse.mount.as_ref().unwrap().slots[1].unwrap()), None);
    }
    horse.apply_lan_look(&json!({"armor":Item::GOLD_INGOT.0, "dye":[1,2,3]}));
    assert_eq!(horse.mount.as_ref().unwrap().slots[1], None);
    let mut enderman = mob(MobKind::Enderman);
    for invalid in [0, STATE_CAPACITY, usize::MAX] {
        enderman.apply_lan_look(&json!({"carried":invalid}));
        assert_eq!(enderman.carried_block, None);
    }
}

/// v1.14 Track 10: an illager's arms, a vex's charge and a ravager's bite
/// last less than the second between full looks, so they come with every
/// pose.
#[test]
fn illager_poses_reach_guests_between_refreshes() {
    use crate::entity::illager::{Spell, State};
    let act = |kind, weapon: Option<Item>, set: fn(&mut State)| {
        let (mut host, mut guest) = (mob(kind), mob(kind));
        host.equipment.set(Slot::MainHand, weapon.map(|i| Stack::new(i, 1)));
        host.sky_light = 0.4;
        transfer(&host, &mut guest, true);
        let calm = mesh(&guest);
        set(host.illager.as_mut().unwrap());
        transfer(&host, &mut guest, false);
        assert_ne!(calm.skinned(), mesh(&guest).skinned(), "{kind:?} acts");
        let acting = guest.illager.as_ref().unwrap().look();
        assert_eq!(acting, host.illager.as_ref().unwrap().look());
        // A host from before this track sends no arms with the pose.
        let mut row = json!({});
        host.write_lan_look(&mut row, false);
        row.as_object_mut().unwrap().remove("illager");
        guest.apply_lan_look(&row);
        assert_eq!(guest.illager.as_ref().unwrap().look(), acting);
        host.illager = mob(kind).illager;
        transfer(&host, &mut guest, false);
        assert_eq!(calm.skinned(), mesh(&guest).skinned(), "{kind:?} is calm again");
    };
    let sword = Item::tool(ToolKind::Sword, Tier::Iron);
    act(MobKind::Pillager, Some(Item::CROSSBOW), |s| (s.charging_crossbow, s.use_ticks) = (true, 15));
    act(MobKind::Vindicator, Some(Item::tool(ToolKind::Axe, Tier::Iron)), |s| s.aggressive = true);
    act(MobKind::Evoker, None, |s| (s.spell, s.spell_ticks) = (Spell::Fangs, 40));
    act(MobKind::Illusioner, Some(Item::BOW), |s| s.aggressive = true);
    act(MobKind::Vex, Some(sword), |s| s.charging = true);
    act(MobKind::Ravager, None, |s| s.attack_tick = 6);
    act(MobKind::Ravager, None, |s| s.stun_tick = 30);
    act(MobKind::Ravager, None, |s| s.roar_tick = 10);
}

/// v1.14 Track 10: the golems' and the witch's quick poses, and what the
/// copper golem carries, on the guest's side.
#[test]
fn golem_and_witch_poses_reach_guests_between_refreshes() {
    let (mut host, mut guest) = (mob(MobKind::IronGolem), mob(MobKind::IronGolem));
    transfer(&host, &mut guest, true);
    let calm = mesh(&guest);
    host.attack_anim = 0.35;
    transfer(&host, &mut guest, false);
    assert_ne!(calm.skinned(), mesh(&guest).skinned());

    let (mut host, mut guest) = (mob(MobKind::CopperGolem), mob(MobKind::CopperGolem));
    let s = host.copper_golem.as_mut().unwrap();
    s.stage = crate::world::copper::Stage::Weathered;
    s.cargo = Some(Stack::new(Item::DIAMOND, 3));
    s.antenna = Some(Stack::new(Block::POPPY, 1));
    transfer(&host, &mut guest, true);
    let calm = mesh(&guest);
    assert_eq!((calm.held_items().len(), calm.placed_blocks().len()), (1, 1));
    for (pose, reach, spin) in [(1, 25, 0), (4, 60, 0), (0, 0, 31), (0, 0, 70)] {
        let s = host.copper_golem.as_mut().unwrap();
        (s.pose, s.interaction_ticks, s.spin_ticks) = (pose, reach, spin);
        transfer(&host, &mut guest, false);
        let s = guest.copper_golem.as_ref().unwrap();
        assert_eq!((s.pose, s.interaction_ticks, s.spin_ticks), (pose, reach, spin));
    }
    // Out of range from a hostile host: held to the longest of each.
    guest.apply_lan_look(&json!({"golem": [255, 255, 255]}));
    let s = guest.copper_golem.as_ref().unwrap();
    assert_eq!((s.pose, s.interaction_ticks, s.spin_ticks), (4, 60, copper_golem::SPIN_TICKS));
    mesh(&guest);
    guest.apply_lan_look(&json!({"golem": [-1, "x", null]}));
    let s = guest.copper_golem.as_ref().unwrap();
    assert_eq!((s.pose, s.interaction_ticks, s.spin_ticks), (0, 0, 0));

    let (mut host, mut guest) = (mob(MobKind::Witch), mob(MobKind::Witch));
    transfer(&host, &mut guest, true);
    let calm = mesh(&guest);
    assert!(calm.held_items().is_empty());
    host.show_witch_potion(Potion::from_id("fire_resistance"));
    transfer(&host, &mut guest, false);
    assert_eq!(guest.witch_potion(), Potion::from_id("fire_resistance"));
    assert_eq!(mesh(&guest).held_items().len(), 1);
    assert_ne!(calm.skinned(), mesh(&guest).skinned(), "her nose lifts");
    host.show_witch_potion(None);
    transfer(&host, &mut guest, false);
    assert_eq!(calm.skinned(), mesh(&guest).skinned());
    guest.apply_lan_look(&json!({"drink": "no_such_potion"}));
    assert_eq!(guest.witch_potion(), None);
}

/// v1.14 Track 12: every variant and state of the land and air mobs a host
/// shows is what its guest draws, coat, layers, tint and pose, and ends on
/// the guest when it ends on the host.
#[test]
fn land_and_air_variants_and_poses_reach_a_guest() {
    use crate::entity::land_air_look;
    // Both ends tick their own animations, as the game and a guest do.
    let settle = |m: &mut Mob| {
        for _ in 0..40 {
            m.tick_count += 1;
            m.tick_anim(DVec3::ZERO);
        }
    };
    for (kind, looks) in [
        (MobKind::Cat, &["persian:collar_blue", "jellie", "calico:sitting", "siamese:lying"][..]),
        (MobKind::Ocelot, &["side"]),
        (MobKind::Fox, &["snow", "sleeping", "snow:sitting", "crouching"]),
        (MobKind::Parrot, &["blue", "yellow_blue:dancing", "grey:sitting"]),
        (MobKind::Goat, &["one_horn", "no_horns", "ramming"]),
        (MobKind::Bee, &["angry", "nectar", "angry:nectar:stung"]),
        (MobKind::Bat, &["resting", "flying"]),
        (MobKind::PolarBear, &["standing"]),
        (MobKind::Panda, &["brown", "lazy:sitting", "eating", "weak:sneezing", "playful:rolling", "scared", "on_back"]),
        (MobKind::Armadillo, &["rolled", "peeking"]),
        (MobKind::Allay, &["holding", "dancing"]),
        (MobKind::Sniffer, &["digging", "sniffing", "scenting", "happy"]),
        (MobKind::HappyGhast, &["harness_lime", "harness_lime:ridden", "harness_black:ropes"]),
        (MobKind::Wolf, &["rusty:armor", "ashen:armor_red:high", "woods:tame:armor_blue:low"]),
    ] {
        for baby in [false, true] {
            let fresh = || {
                let mut m = mob(kind);
                m.baby = baby;
                m
            };
            for look in looks {
                let (mut host, mut guest) = (fresh(), fresh());
                assert!(land_air_look::pose(&mut host, look).is_some(), "{kind:?} {look}");
                let send = |host: &Mob, guest: &mut Mob| {
                    let mut row = json!({});
                    host.write_lan_look(&mut row, true);
                    let bytes = Packet::State(json!({"mobs":[row]})).encode().unwrap();
                    let Packet::State(state) = Packet::decode(&bytes[4..]).unwrap() else { panic!("expected a state") };
                    guest.apply_lan_look(&state["mobs"][0]);
                };
                // Twice: a guest eases a fox's crouch from one look to the next.
                send(&host, &mut guest);
                send(&host, &mut guest);
                settle(&mut host);
                settle(&mut guest);
                let (a, b) = (mesh(&host), mesh(&guest));
                assert_eq!(a.skinned(), b.skinned(), "{kind:?} {look} (baby: {baby})");
                assert_eq!(a.held_items().len(), b.held_items().len(), "{kind:?} {look}");
                assert_eq!(a.placed_blocks(), b.placed_blocks(), "{kind:?} {look}");
                for (a, b) in a.held_items().iter().zip(b.held_items()) {
                    assert_eq!((a.stack.item, a.transform), (b.stack.item, b.transform), "{kind:?} {look}");
                }
                // It is over.
                let mut done = fresh();
                settle(&mut done);
                done.uuid = host.uuid;
                send(&done, &mut guest);
                send(&done, &mut guest);
                settle(&mut done);
                settle(&mut guest);
                assert_eq!(mesh(&done).skinned(), mesh(&guest).skinned(), "{kind:?} {look} stays on the guest");
            }
        }
    }
}

/// The optional keys take nothing out of range from a guest's connection.
#[test]
fn land_and_air_fields_are_bounded() {
    for lower in [json!(-1.0), json!(7), json!("1"), json!(null)] {
        let mut goat = mob(MobKind::Goat);
        goat.apply_lan_look(&json!({ "lower": lower }));
        assert!((0.0..=1.0).contains(&goat.animal.as_ref().unwrap().ramming), "{lower}");
    }
    let mut panda = mob(MobKind::Panda);
    for snack in [json!(65536), json!([1, 0, 0, "", 0, null, false]), json!("bamboo")] {
        panda.apply_lan_look(&json!({ "snack": snack }));
        assert_eq!(panda.animal.as_ref().unwrap().mouth, None);
    }
    let mut parrot = mob(MobKind::Parrot);
    parrot.apply_lan_look(&json!({ "dancing": 1 }));
    assert!(!parrot.animal.as_ref().unwrap().dancing);
    let mut ghast = mob(MobKind::HappyGhast);
    ghast.apply_lan_look(&json!({ "ropes": "yes" }));
    assert!(!ghast.happy_ghast.as_ref().unwrap().ropes);
}

/// v1.14 Track 13: what the host's mob did in `ticks` ticks, streamed to a
/// guest's copy between two full looks.
fn stream(host: &mut Mob, guest: &mut Mob, ticks: u32) {
    for _ in 0..ticks {
        host.advance_walk(DVec3::ZERO);
        let mut row = json!({});
        host.write_lan_look(&mut row, false);
        guest.tick_count = host.tick_count.wrapping_sub(1);
        guest.apply_lan_look(&row);
        guest.animate_replica(crate::entity::motion::TICK);
    }
}

/// Whether a mob stands on the ground decides its pose: an axolotl lies
/// down, a turtle walks on its flippers, birds and bees fold their wings.
#[test]
fn guests_know_which_mobs_stand_on_the_ground() {
    for (kind, baby) in [
        (MobKind::Axolotl, false),
        (MobKind::Axolotl, true),
        (MobKind::Turtle, false),
        (MobKind::Turtle, true),
        (MobKind::Chicken, false),
        (MobKind::Parrot, false),
        (MobKind::Bee, false),
        (MobKind::Rabbit, false),
    ] {
        let (mut host, mut guest) = (mob(kind), mob(kind));
        (host.baby, guest.baby) = (baby, baby);
        for ground in [true, false] {
            host.on_ground = ground;
            stream(&mut host, &mut guest, 15);
            assert_eq!(guest.on_ground, ground, "{kind:?}");
            let drawn = |m: &Mob| {
                let mut mesh = model::EntityMesh::default();
                model::build(std::slice::from_ref(m), DVec3::NEG_X * 8.0, Vec3::X, 100.0, 0.5, &mut mesh);
                format!("{:?} {:?}", mesh.skinned(), mesh.boxes())
            };
            assert_eq!(drawn(&host), drawn(&guest), "{kind:?} {baby} {ground}");
        }
    }
}

/// A frog's tongue is out for half a second and a full look comes once a
/// second, so what a water mob does for a moment goes with its pose.
#[test]
fn a_water_mob_s_short_poses_reach_guests_between_looks() {
    type Act = fn(&mut Mob, bool);
    let set: [(MobKind, Act); 6] = [
        (MobKind::Frog, |m, on| m.frog.as_mut().unwrap().pose = if on { 1 } else { 0 }),
        (MobKind::Frog, |m, on| m.frog.as_mut().unwrap().pose = if on { 3 } else { 0 }),
        (MobKind::Frog, |m, on| m.frog.as_mut().unwrap().pose = if on { 4 } else { 0 }),
        (MobKind::GlowSquid, |m, on| m.aquatic.as_mut().unwrap().dark = if on { 100 } else { 0 }),
        (MobKind::Axolotl, |m, on| m.aquatic.as_mut().unwrap().play_dead = if on { 10.0 } else { 0.0 }),
        (MobKind::Pufferfish, |m, on| m.aquatic.as_mut().unwrap().puff = if on { 2 } else { 0 }),
    ];
    for (i, (kind, act)) in set.into_iter().enumerate() {
        let (mut host, mut guest) = (mob(kind), mob(kind));
        (host.in_water, host.block_light) = (kind != MobKind::Frog, 0.0);
        transfer(&host, &mut guest, true);
        stream(&mut host, &mut guest, 12);
        for on in [true, false] {
            let before = mesh(&guest).skinned().to_vec();
            act(&mut host, on);
            // Far enough in for a croak's throat to show.
            stream(&mut host, &mut guest, if i == 1 && on { 12 } else { 3 });
            let after = mesh(&guest).skinned().to_vec();
            assert_eq!(after, mesh(&host).skinned(), "{kind:?} {i} {on}");
            assert_ne!(after, before, "{kind:?} {i} {on}: it shows");
        }
    }
}
