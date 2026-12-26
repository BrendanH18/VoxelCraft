use super::*;
use crate::entity::{
    Ctx, EntityEvent, PlayerId, Target, equipment::Slot, frog, hostiles::Freezing, leash::Leash, nether,
};
use crate::inventory::{Stack, StackName};
use crate::item::Item;
use crate::nbt::{Compound, Tag};
use crate::physics::test_util::Grid;
use crate::scoreboard::Criterion;
use crate::simulation::{difficulty::Difficulty, effects::Effect, lighting::SpawnLight};
use crate::world::{block::Block, terrain::Dimension};
use glam::{DVec3, IVec3};

mod references;

const AT: DVec3 = DVec3::new(0.5, 1., 0.5);
const OLD: Uuid = Uuid(0x123456789abcdef);

fn ctx() -> Ctx {
    Ctx {
        spawn_light: SpawnLight::NIGHT,
        players: vec![Target::new(PlayerId::HOST, AT + 10. * DVec3::X, true)],
        daylight: 0.,
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    }
}

fn name() -> StackName {
    StackName::styled(&crate::text::Text::colored("Rosa", 0xac1270)).unwrap()
}

fn mark(m: &mut Mob) {
    m.uuid = OLD;
    m.name = name();
    m.tags.add("west");
    m.tags.add("red");
    let mut data = Compound::new();
    data.put("plot", Tag::Long(104));
    m.custom_data = Some(data.into());
    m.can_pick_up_loot = true;
    m.persistent = true;
    m.portal_cooldown = 47;
    m.effects.add(Effect::Speed, 1, 400);
    for flag in [
        Flag::NoGravity,
        Flag::Invulnerable,
        Flag::Silent,
        Flag::Glowing,
        Flag::Invisible,
        Flag::CustomNameVisible,
        Flag::HasVisualFire,
        Flag::LeftHanded,
    ] {
        m.flags.set(flag, true);
    }
}

fn board() -> Scoreboard {
    let mut board = Scoreboard::default();
    board.add_objective("points", Criterion::Dummy, "Points");
    board.set(&OLD.to_string(), "points", 5, None);
    board.add_team("blue");
    board.join(&OLD.to_string(), "blue");
    board
}

fn check_common(m: &Mob) {
    assert!(m.uuid.is_some() && m.uuid != OLD);
    assert_eq!(m.name, name());
    assert!(m.tags.has("west") && m.tags.has("red"));
    assert_eq!(m.custom_data.as_ref().unwrap().get("plot"), Some(&Tag::Long(104)));
    assert!(m.silent() && m.no_gravity() && m.persistent);
    assert!(m.flags.has(Flag::Invulnerable) && m.flags.has(Flag::CustomNameVisible));
    assert!(!m.flags.has(Flag::HasVisualFire) && !m.flags.has(Flag::Invisible) && !m.flags.has(Flag::Glowing));
    assert!(m.portal_cooldown > 0 && m.effects.has(Effect::Speed));
}

fn check_team(board: &Scoreboard, m: &Mob) {
    assert!(board.team_of(&OLD.to_string()).is_none());
    assert!(board.score(&OLD.to_string(), "points").is_none());
    assert!(board.score(&m.uuid.to_string(), "points").is_none());
    assert_eq!(board.team_of(&m.uuid.to_string()).unwrap().name, "blue");
}

#[test]
fn zombification_replaces_the_holder_and_keeps_only_eligible_effects_and_loot_settings() {
    for kind in [MobKind::Piglin, MobKind::PiglinBrute, MobKind::Hoglin] {
        let mut e = Entities::new(445);
        e.spawn(kind, AT);
        let m = &mut e.mobs[0];
        mark(m);
        m.health = 1.;
        m.effects.add(Effect::Poison, 0, 400);
        m.effects.add(Effect::Glowing, 0, 400);
        m.nether.as_mut().unwrap().zombify = nether::ZOMBIFY_TIME - 0.01;
        let hat = Stack::new(Item::DIAMOND, 1).with_name("Hat").unwrap();
        m.equipment.set(Slot::Head, Some(hat));
        m.equipment.set_drop_chance(Slot::Head, 0.375);
        let mut b = board();
        let events = e.update(0.05, &Grid::flat(0), &ctx());
        assert!(!events.iter().any(|event| matches!(event, EntityEvent::Sound { .. })));
        e.apply_conversion_scores(&mut b);
        let m = &e.mobs[0];
        assert_eq!(m.kind, if kind == MobKind::Hoglin { MobKind::Zoglin } else { MobKind::ZombifiedPiglin });
        check_common(m);
        check_team(&b, m);
        assert_eq!(m.health, m.max_health());
        assert!(m.flags.has(Flag::LeftHanded));
        assert_eq!(m.can_pick_up_loot, kind != MobKind::Hoglin);
        assert_eq!(m.equipment.get(Slot::Head), Some(&hat));
        assert_eq!(m.equipment.drop_chance(Slot::Head), 0.375);
        assert!(m.glowing() && m.effects.has(Effect::Nausea));
        assert!(!m.effects.has(Effect::Poison));
        let mut reopened = Entities::new(447);
        reopened.load_nether_mobs(&e.nether_mobs_to_string());
        assert_eq!(reopened.mobs[0].uuid, m.uuid);
        check_common(&reopened.mobs[0]);
        check_team(&b, &reopened.mobs[0]);
    }
}

#[test]
fn no_ai_tadpoles_age_and_grow_into_persistent_frogs_with_a_new_holder() {
    let mut e = Entities::new(33);
    e.spawn(MobKind::Tadpole, AT);
    let m = &mut e.mobs[0];
    mark(m);
    m.flags.set(Flag::NoAi, true);
    m.persistent = false;
    m.frog.as_mut().unwrap().age = frog::GROW_TICKS - 1;
    m.frog.as_mut().unwrap().age_locked = true;
    m.equipment.set(Slot::Head, Some(Stack::new(Item::DIAMOND, 1)));
    let w = Grid::flat(0);
    e.update(0.05, &w, &ctx());
    assert_eq!(e.mobs[0].kind, MobKind::Tadpole);
    e.mobs[0].frog.as_mut().unwrap().age_locked = false;
    let uid = e.mobs[0].uid;
    let events = e.update(0.05, &w, &ctx());
    assert!(!events.iter().any(|event| matches!(event, EntityEvent::Sound { .. })));
    let mut b = board();
    e.apply_conversion_scores(&mut b);
    let frog = &e.mobs[0];
    assert_eq!((frog.kind, frog.uid), (MobKind::Frog, uid));
    check_common(frog);
    check_team(&b, frog);
    assert!(frog.no_ai() && !frog.can_pick_up_loot && frog.equipment.is_empty());
    assert!(!frog.came_from_bucket());
}

#[test]
fn shearing_and_lightning_keep_links_but_never_reuse_the_scoreboard_uuid() {
    let mut e = Entities::new(12);
    e.spawn(MobKind::Mooshroom, AT);
    let m = &mut e.mobs[0];
    mark(m);
    m.flags.set(Flag::NoAi, true);
    m.uid = 88;
    m.effects.add(Effect::Absorption, 1, 400);
    m.effects.set_absorption(3.);
    m.age = 993;
    m.age_locked = true;
    m.forced_age = 22;
    m.vel = DVec3::X;
    m.damage_cooldown = 9;
    m.fall_distance = 3.25;
    m.waypoint_icon = Some(Default::default());
    m.attributes
        .get_or_insert_with(Default::default)
        .set_base(crate::entity::attributes::by_id("max_health").unwrap(), 130.);
    m.riding = Some(32);
    m.player_passenger = Some(PlayerId::HOST);
    m.leash = Some(Leash::Fence(IVec3::ZERO));
    m.equipment.set(Slot::Head, Some(Stack::new(Item::DIAMOND, 1)));
    m.thunder_transform(1, 2);
    assert_eq!(m.uuid, OLD, "lightning changes the coat in place");
    assert!(e.use_mooshroom(0, Item::SHEARS).is_some());
    let mut b = board();
    e.apply_conversion_scores(&mut b);
    let m = &e.mobs[0];
    check_common(m);
    check_team(&b, m);
    assert_eq!((m.kind, m.uid, m.age, m.forced_age), (MobKind::Cow, 88, 993, 22));
    assert_eq!(m.effects.absorption(), 8., "the copied Absorption II effect starts at full strength");
    assert!(m.attributes.is_none() && m.waypoint_icon.is_none());
    assert_eq!((m.damage_cooldown, m.fall_distance), (9, 3.25));
    assert!(m.no_ai() && !m.age_locked && !m.can_pick_up_loot && m.equipment.is_empty());
    assert_eq!((m.vel, m.riding, m.player_passenger), (DVec3::X, Some(32), Some(PlayerId::HOST)));
    assert_eq!(m.leash, Some(Leash::Fence(IVec3::ZERO)));

    for (from, to) in [(MobKind::Pig, MobKind::ZombifiedPiglin), (MobKind::Villager, MobKind::Witch)] {
        let mut m = Mob::new(from, AT, 0.);
        mark(&mut m);
        m.age = -101;
        m.equipment.set(Slot::Head, Some(Stack::new(Item::DIAMOND, 1)));
        assert!(m.thunder_transform(2, 2));
        check_common(&m);
        assert_eq!(m.kind, to);
        assert!(m.equipment.get(Slot::Head).is_none());
        assert_eq!(m.can_pick_up_loot, from == MobKind::Pig);
        assert_eq!(m.is_baby(), from == MobKind::Pig);
    }
}

#[test]
fn water_and_snow_trackers_convert_through_the_normal_tick_and_pause_with_no_ai() {
    for (from, to) in [(MobKind::Zombie, MobKind::Drowned), (MobKind::Skeleton, MobKind::Stray)] {
        let mut e = Entities::new(88);
        let mut w = Grid::flat(0);
        let mut m = Mob::new(from, AT, 0.);
        mark(&mut m);
        m.flags.set(Flag::NoAi, true);
        if from == MobKind::Zombie {
            w.set(IVec3::new(0, 2, 0), Block::WATER);
            m.water_conversion.remaining = 0;
        } else {
            w.set(IVec3::Y, crate::world::scaffolding::POWDER_SNOW);
            let mut f = Freezing::converting();
            f.conversion = Some(0);
            m.freezing = Some(f);
        }
        e.mobs.push(m);
        e.update(0.05, &w, &ctx());
        assert_eq!((e.mobs[0].kind, e.mobs[0].uuid), (from, OLD));
        e.mobs[0].flags.set(Flag::NoAi, false);
        e.update(0.05, &w, &ctx());
        let mut b = board();
        e.apply_conversion_scores(&mut b);
        let m = &e.mobs[0];
        assert_eq!(m.kind, to);
        check_common(m);
        check_team(&b, m);
        assert!(m.flags.has(Flag::LeftHanded) && m.can_pick_up_loot);
    }
}

#[test]
fn infection_and_cure_in_one_scoreboard_pass_transfer_the_team_twice() {
    use crate::entity::{villager::Profession, villager_gossip::MAJOR_POSITIVE};

    let mut e = Entities::new(220);
    e.spawn(MobKind::Zombie, AT + DVec3::X);
    e.spawn(MobKind::Villager, AT);
    e.mobs[0].difficulty = Difficulty::Hard;
    e.mobs[0].flags.set(Flag::Silent, true);
    let m = &mut e.mobs[1];
    mark(m);
    m.health = 0.25;
    m.age = -250;
    let v = m.villager.as_mut().unwrap();
    v.set_profession(Profession::Cleric);
    v.level = 2;
    v.xp = 12;
    v.map_variant = Some("taiga".into());
    v.gossip.add(PlayerId::HOST, MAJOR_POSITIVE, 20);
    v.home = Some(IVec3::X);
    v.job = Some(IVec3::Z);
    v.food[0] = Some(Stack::new(Item::DIAMOND, 1));
    let mut events = vec![];
    e.infect_or_hit(0, 1, &mut events);
    assert_eq!(e.mobs[1].kind, MobKind::Villager, "invulnerability prevents a killing blow");
    e.mobs[1].flags.set(Flag::Invulnerable, false);
    e.infect_or_hit(0, 1, &mut events);
    let m = &mut e.mobs[1];
    assert_eq!(m.kind, MobKind::ZombieVillager);
    assert!(m.can_pick_up_loot && m.is_baby() && m.silent() && m.tags.has("west"));
    let v = m.villager.as_ref().unwrap();
    assert!(v.home.is_none() && v.job.is_none() && v.food[0].is_none());
    assert!(!events.iter().any(|event| matches!(event, EntityEvent::Sound { .. })));
    let middle = m.uuid;
    assert_ne!(middle, OLD);
    m.flags.set(Flag::Invulnerable, true);
    m.can_pick_up_loot = false;
    m.convert_left = 0.05;
    e.update(0.05, &Grid::flat(0), &ctx());
    let mut b = board();
    e.apply_conversion_scores(&mut b);
    let m = &e.mobs[1];
    assert_eq!(m.kind, MobKind::Villager);
    assert_ne!(m.uuid, middle);
    assert!(b.team_of(&middle.to_string()).is_none());
    check_common(m);
    check_team(&b, m);
    assert!(m.can_pick_up_loot && m.is_baby() && m.effects.has(Effect::Nausea));
    let v = m.villager.as_ref().unwrap();
    assert_eq!((v.profession, v.level, v.xp), (Profession::Cleric, 2, 12));
    assert_eq!(v.map_variant.as_deref(), Some("taiga"));
    assert_eq!(v.gossip.reputation(PlayerId::HOST), 100);
}

#[test]
fn every_split_child_gets_the_team_and_common_fields_without_gear_or_leash() {
    for kind in [MobKind::Slime, MobKind::MagmaCube, MobKind::SulfurCube] {
        let mut e = Entities::new(511);
        let mut m = Mob::new(kind, AT, 0.);
        mark(&mut m);
        if kind == MobKind::SulfurCube {
            m.set_sulfur_size(2);
            m.sulfur_cube.as_mut().unwrap().from_bucket = true;
        } else {
            m.set_size(2);
        }
        m.flags.set(Flag::NoAi, true);
        m.health = 0.;
        m.dying = Some(2.);
        m.equipment.set(Slot::Head, Some(Stack::new(Item::DIAMOND, 1)));
        m.leash = Some(Leash::Fence(IVec3::ZERO));
        e.mobs.push(m);
        e.update(0.05, &Grid::flat(0), &ctx());
        let mut b = board();
        e.apply_conversion_scores(&mut b);
        assert!((2..=4).contains(&e.mobs.len()));
        for (i, child) in e.mobs.iter().enumerate() {
            check_common(child);
            check_team(&b, child);
            assert!(e.mobs[..i].iter().all(|sibling| sibling.uuid != child.uuid));
            assert!(child.no_ai() && child.flags.has(Flag::LeftHanded));
            assert_eq!(child.came_from_bucket(), kind == MobKind::SulfurCube);
            assert!(child.leash.is_none() && child.equipment.is_empty() && !child.can_pick_up_loot);
        }
    }
}

#[test]
fn bucket_stack_and_command_roundtrips_keep_the_bucket_whitelist_only() {
    use crate::commands::entity_nbt::{stack_from_tag, stack_tag};

    for kind in [
        MobKind::Cod,
        MobKind::Salmon,
        MobKind::TropicalFish,
        MobKind::Pufferfish,
        MobKind::Axolotl,
        MobKind::Tadpole,
        MobKind::SulfurCube,
    ] {
        let mut e = Entities::new(551);
        e.spawn(kind, AT);
        let m = &mut e.mobs[0];
        mark(m);
        m.persistent = kind == MobKind::Axolotl;
        m.flags.set(Flag::NoAi, true);
        m.health = 1.2345;
        m.leash = Some(Leash::Player(PlayerId::HOST));
        if let Some(t) = &mut m.frog {
            t.age = 1203;
            t.age_locked = true;
        }
        let filled =
            e.take_bucketed(0, crate::entity::aquatic::bucket_item(kind).unwrap_or(crate::entity::sulfur_cube::BUCKET));
        assert!(e.mobs.is_empty());
        assert!(e.items.iter().any(|item| item.stack.item == Item::LEAD));
        let mut b = board();
        e.apply_conversion_scores(&mut b);
        assert!(b.score(&OLD.to_string(), "points").is_none() && b.team_of(&OLD.to_string()).is_none());

        let tag = stack_tag(&filled);
        let data = tag.compound("components").unwrap().compound("minecraft:bucket_entity_data").unwrap();
        assert_eq!(data.get("Health"), Some(&Tag::Float(1.2345)));
        for key in ["NoAI", "NoGravity", "Invulnerable", "Glowing", "Silent"] {
            assert_eq!(data.get(key), Some(&Tag::Byte(1)));
        }
        assert_eq!(data.contains("PersistenceRequired"), kind == MobKind::Axolotl);
        for key in [
            "CustomName",
            "CustomNameVisible",
            "Invisible",
            "LeftHanded",
            "HasVisualFire",
            "Tags",
            "data",
            "Team",
            "UUID",
            "active_effects",
            "PortalCooldown",
            "CanPickUpLoot",
        ] {
            assert!(!data.contains(key), "{key} is not bucket data");
        }
        let restored = stack_from_tag(&tag).unwrap();
        assert_eq!(restored, filled);
        assert!(e.release_water_creature(restored, AT) || e.release_sulfur_cube(restored, AT));
        let id = e.give_uuid(crate::entity::targets::Key::Mob(0)).unwrap();
        assert!(id.is_some() && id != OLD);
        e.apply_conversion_scores(&mut b);
        assert!(b.team_of(&id.to_string()).is_none() && b.score(&id.to_string(), "points").is_none());
        let m = &e.mobs[0];
        assert_eq!(m.kind, kind);
        assert_eq!(m.name, name());
        assert_eq!(m.health, 1.2345);
        assert!(m.came_from_bucket() && m.no_ai() && m.no_gravity() && m.silent() && m.glowing());
        assert!(m.flags.has(Flag::Invulnerable) && !m.flags.has(Flag::CustomNameVisible));
        assert!(!m.invisible() && !m.flags.has(Flag::HasVisualFire));
        assert!(m.leash.is_none() && m.tags.is_empty() && m.effects.iter().next().is_none());
        assert!(m.custom_data.is_none());
        assert!(m.team.is_none() && m.portal_cooldown == 0 && !m.can_pick_up_loot);
        assert_eq!(m.persistent, kind == MobKind::Axolotl);
        if let Some(t) = &m.frog {
            assert_eq!((t.age, t.age_locked), (1203, true));
        }
        let mut loaded = Entities::new(553);
        loaded.load_nether_mobs(&e.nether_mobs_to_string());
        let m = &loaded.mobs[0];
        assert!(m.came_from_bucket() && m.no_ai() && m.silent() && m.glowing());
        assert_eq!(m.persistent, kind == MobKind::Axolotl);
        assert_eq!(m.name, name());
    }
}

#[test]
fn editing_the_typed_component_does_not_reveal_the_old_packed_values() {
    use crate::commands::entity_nbt::{stack_from_tag, stack_tag};

    let mut e = Entities::new(22);
    e.spawn(MobKind::Tadpole, AT);
    let m = &mut e.mobs[0];
    m.health = 1.;
    let t = m.frog.as_mut().unwrap();
    t.age = 1551;
    t.age_locked = true;
    let packed = t.bucket(m.health);
    let mut bucket = e.take_bucketed(0, Item::TADPOLE_BUCKET);
    assert_eq!(bucket.entity_data, 0);
    bucket.entity_data = packed; // early 1.15 save with both representations
    let mut tag = stack_tag(&bucket);
    let Some(Tag::Compound(components)) = tag.get_mut("components") else { panic!() };
    components.put("minecraft:bucket_entity_data", crate::nbt::parse("{Silent:1b}").unwrap());
    assert!(e.release_water_creature(stack_from_tag(&tag).unwrap(), AT));
    let m = &e.mobs[0];
    let t = m.frog.as_ref().unwrap();
    assert!(m.silent() && !m.persistent && m.health == m.max_health());
    assert_eq!((t.age, t.age_locked), (0, false));
}

#[test]
fn bucket_stack_data_and_sulfur_age_apply_separately_from_mob_flags_and_size() {
    let bucket = crate::agent::item_argument::parse(
        "sulfur_cube_bucket[custom_data={plot:7},bucket_entity_data={age:-32320,age_locked:true,Health:6.75}]",
    )
    .unwrap();
    let mut e = Entities::new(25);
    assert!(e.release_sulfur_cube(bucket, AT));
    let mut copy = Entities::new(26);
    copy.load_nether_mobs(&e.nether_mobs_to_string());
    for entities in [&mut e, &mut copy] {
        let m = &entities.mobs[0];
        assert_eq!(m.custom_data.as_ref().unwrap().int("plot"), Some(7));
        assert_eq!((m.age, m.size, m.health), (-32320, 2, 6.75));
        assert!(m.baby && m.age_locked && m.came_from_bucket());
        assert!(entities.use_sulfur_cube(0, Some(Stack::new(Item::BUCKET, 1))).is_none());
    }
}

#[test]
fn potion_glow_does_not_become_a_bucket_flag_and_fish_survive_without_persistence_required() {
    let mut e = Entities::new(12);
    e.spawn(MobKind::Cod, AT);
    e.mobs[0].effects.add(Effect::Glowing, 0, 400);
    let bucket = e.take_bucketed(0, Item::COD_BUCKET);
    assert!(e.release_water_creature(bucket, AT));
    assert!(!e.mobs[0].glowing() && !e.mobs[0].persistent);
    let mut reloaded = Entities::new(13);
    reloaded.load_nether_mobs(&e.nether_mobs_to_string());
    let mut far = ctx();
    far.players = vec![Target::new(PlayerId::HOST, AT + DVec3::X * 100., true)];
    reloaded.spawn(MobKind::Cod, AT);
    let cap = crate::entity::category::SpawnState::new(&[AT], &reloaded.mobs, |_| true);
    assert_eq!(cap.count(MobKind::Cod.category()), 1, "only the wild cod counts towards the cap");
    reloaded.update(0.05, &Grid::flat(0), &far);
    assert_eq!(reloaded.mobs.len(), 1);
    assert!(reloaded.mobs[0].came_from_bucket() && !reloaded.mobs[0].persistent);
}
