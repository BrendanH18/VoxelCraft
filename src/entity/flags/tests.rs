use super::*;
use crate::entity::{
    Arrow, Ctx, EntityEvent, ItemEntity, MobKind, MobSound, PlayerId, PlayerMelee, Rng, Target, XpOrb,
    decor::Decor,
    minecart::{CartKind, Minecart},
    tnt::PrimedTnt,
};
use crate::inventory::{Inventory, Stack};
use crate::item::Item;
use crate::physics::test_util::Grid;
use crate::world::terrain::Dimension;
use glam::{DVec3, IVec3, Vec3};

const AT: DVec3 = DVec3::new(0.5, 8.0, 0.5);

fn ctx() -> Ctx {
    Ctx {
        spawn_light: crate::simulation::lighting::SpawnLight::DAY,
        players: vec![Target::new(PlayerId::HOST, AT + DVec3::X * 2., true)],
        daylight: 0.,
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    }
}

fn flags(bits: &[Flag]) -> Flags {
    let mut flags = Flags::default();
    for &bit in bits {
        flags.set(bit, true);
    }
    flags
}

fn data(bits: &[Flag]) -> MapData {
    MapData { flags: flags(bits), name: StackName::new("Park, #1; West").unwrap() }
}

#[test]
fn no_ai_stops_attacking_and_travel_but_keeps_age_effects_and_death() {
    let (world, ctx) = (Grid::flat(0), ctx());
    let mut e = Entities::new(1);
    e.spawn(MobKind::Zombie, AT);
    let m = &mut e.mobs[0];
    let yaw = m.yaw;
    m.flags.set(Flag::NoAi, true);
    m.vel = DVec3::Y * 2.;
    m.effects.add(Effect::Glowing, 0, 5);
    for _ in 0..20 {
        let events = e.update(0.05, &world, &ctx);
        assert!(!events.iter().any(|event| matches!(event, EntityEvent::PlayerHit { .. })));
        assert_eq!((e.mobs[0].pos, e.mobs[0].yaw), (AT, yaw));
    }
    assert!(!e.mobs[0].glowing());
    e.mob_index.rebuild(&e.mobs);
    assert_eq!(e.mob_index.nearest(&e.mobs, AT, 2., |m| m.kind == MobKind::Zombie), Some(0));
    e.mobs[0].can_pick_up_loot = true;
    let sword = Item::tool(crate::item::ToolKind::Sword, crate::item::Tier::Diamond);
    e.items.push(ItemEntity::new(Stack::new(sword, 1), AT, DVec3::ZERO, 0., &mut e.rng));
    e.mobs_pick_up_loot(&mut Vec::new());
    assert_eq!(e.mobs[0].main_hand().map(|s| s.item), Some(sword));
    e.mobs[0].flags.set(Flag::NoAi, false);
    e.update(0.05, &world, &ctx);
    assert_ne!(e.mobs[0].pos, AT);
    let mut cow = Mob::new(MobKind::Cow, AT, 0.0);
    cow.flags.set(Flag::NoAi, true);
    cow.baby = true;
    cow.age = -2;
    let mut rng = Rng::new(1);
    for _ in 0..2 {
        cow.update(0.05, &world, &ctx, &mut rng, &mut Vec::new());
    }
    assert!(!cow.is_baby());
    assert!(cow.damage(100., None, &mut rng));
    cow.update(0.05, &world, &ctx, &mut rng, &mut Vec::new());
    assert!(cow.dying.is_some_and(|t| t > 0.));
}

#[test]
fn no_ai_does_not_grant_persistence() {
    use crate::entity::endermite::MAX_LIFE;
    let mut e = Entities::new(2);
    e.spawn(MobKind::Endermite, AT);
    let m = &mut e.mobs[0];
    m.flags.set(Flag::NoAi, true);
    m.endermite.as_mut().unwrap().life = MAX_LIFE - 1;
    m.persistent = true;
    e.update(0.05, &Grid::flat(0), &ctx());
    assert_eq!(e.mobs[0].endermite.as_ref().unwrap().life, MAX_LIFE - 1);
    e.mobs[0].persistent = false;
    e.update(0.05, &Grid::flat(0), &ctx());
    assert!(e.mobs.is_empty());
}

#[test]
fn silent_keeps_a_neighbours_sound_and_the_fuse_game_event() {
    let mut m = Mob::new(MobKind::Creeper, AT, 0.);
    m.flags = flags(&[Flag::NoAi, Flag::Silent]);
    m.ignited = true;
    let mut events = vec![EntityEvent::Sound { sound: MobSound::Bow, pos: AT }];
    m.update(0.05, &Grid::flat(0), &ctx(), &mut Rng::new(2), &mut events);
    assert!(m.fuse > 0.);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, EntityEvent::Vibration { event: crate::world::vibration::GameEvent::PrimeFuse, .. }))
    );
    assert!(matches!(events.first(), Some(EntityEvent::Sound { sound: MobSound::Bow, .. })));
    assert_eq!(events.iter().filter(|e| matches!(e, EntityEvent::Sound { .. })).count(), 1);
}

#[test]
fn silent_still_allows_brushing_a_stationary_animal() {
    let mut e = Entities::new(7);
    e.spawn(MobKind::Armadillo, AT);
    e.mobs[0].flags = flags(&[Flag::Silent, Flag::NoAi]);
    assert!(e.brush_armadillo(0));
    assert_eq!(e.items[0].stack.item, Item::ARMADILLO_SCUTE);
    assert!(e.pending_sounds.is_empty());
    e.mobs[0].flags.set(Flag::Silent, false);
    assert!(e.brush_armadillo(0));
    assert_eq!(e.items.len(), 2);
    assert!(matches!(e.pending_sounds.as_slice(), [EntityEvent::Sound { .. }]));
}

#[test]
fn no_gravity_keeps_motion_drag_and_fuses_live() {
    let world = Grid::flat(0);
    let mut ctx = ctx();
    ctx.players.clear();
    let mut e = Entities::new(2);
    let data = data(&[Flag::NoGravity]);
    e.spawn(MobKind::Cow, AT);
    e.mobs[0].flags = data.flags;
    e.mobs[0].vel = DVec3::X;
    e.items.push(ItemEntity::new(Stack::new(Item::DIAMOND, 1), AT, DVec3::X, 1., &mut e.rng));
    e.orbs.push(XpOrb::new(1, AT, &mut e.rng));
    e.orbs[0].vel = DVec3::ZERO;
    e.tnt.push(PrimedTnt::new(AT, DVec3::ZERO, 3.));
    e.minecarts.push(Minecart::new(1, CartKind::Rideable, AT + DVec3::Z * 8.0));
    e.arrows.push(Arrow::shot(AT + DVec3::Z * 3.0, DVec3::X, 0.5, true));
    e.decor.push(Decor::dispensed_stand(IVec3::new(4, 8, 0), 0.0));
    // ArmorStand.hasPhysics disables travel itself under NoGravity.
    e.decor[0].vel = DVec3::Y * 0.5;
    for key in e.other_targets() {
        e.set_target_map_data(key, data, 0);
    }
    let start = e.other_targets().map(|k| (k, e.target_placement(k).unwrap().pos.y)).collect::<Vec<_>>();
    for _ in 0..4 {
        e.update(0.05, &world, &ctx);
    }
    for (key, y) in start {
        assert_eq!(e.target_placement(key).unwrap().pos.y, y, "{key:?}");
    }
    assert_eq!(e.mobs[0].pos.y, AT.y);
    assert!(e.mobs[0].pos.x > AT.x && e.items[0].pos.x > AT.x);
    assert!(e.items[0].vel.x < 1.0 && e.tnt[0].fuse < 3.);
    e.mobs[0].flags = Flags::default();
    e.items[0].map_data = MapData::default();
    for _ in 0..3 {
        e.update(0.05, &world, &ctx);
    }
    assert!(e.mobs[0].pos.y < AT.y && e.items[0].pos.y < AT.y);
}

#[test]
fn invulnerability_blocks_damage_and_knockback_without_immunity_to_creative() {
    let mut e = Entities::new(3);
    e.spawn(MobKind::Cow, AT);
    e.mobs[0].flags.set(Flag::Invulnerable, true);
    let hit = PlayerMelee {
        held: None,
        bonus: 1.,
        strength: 1.,
        critical: false,
        sprint_knockback: true,
        origin: AT + DVec3::X,
        yaw: 0.,
        sweep: false,
        owner: PlayerId::HOST,
        smash: 0.,
        armor_effectiveness: 0.,
        pitch: 0.,
        sweep_ratio: None,
    };
    assert!(!e.player_melee_landed(0, hit).1);
    assert_eq!(e.mobs[0].vel, DVec3::ZERO);
    e.explode(&Grid::flat(0), AT + DVec3::Y, 4.);
    assert_eq!(e.mobs[0].health, 10.);
    assert!(e.player_melee_as(0, hit, true).1);
    assert!(e.mobs[0].health < 10.);
    assert!(e.mobs[0].refuses_hit(100.));
    assert!(e.mobs[0].flags.has(Flag::Invulnerable));
}

#[test]
fn creative_exemption_follows_the_shooter_and_each_swept_mob() {
    let world = Grid::flat(0);
    for creative in [false, true] {
        let mut c = ctx();
        c.players[0].pos = AT - 5. * DVec3::X;
        c.players[0].targetable = !creative;
        c.players[0].invulnerable = creative;
        let mut e = Entities::new(5);
        for pos in [AT, AT + DVec3::Z] {
            let mut m = Mob::new(MobKind::Cow, pos, 0.);
            m.flags = flags(&[Flag::Invulnerable, Flag::NoAi]);
            e.mobs.push(m);
        }
        let mut arrow = Arrow::shot(AT - 2. * DVec3::X + DVec3::Y * 0.8, DVec3::X, 1., true);
        arrow.owner = Some(PlayerId::HOST);
        e.arrows.push(arrow);
        for _ in 0..3 {
            e.update(0.05, &world, &c);
        }
        assert_eq!(e.mobs[0].health < 10., creative);
        if !creative {
            assert!(e.arrows[0].velocity().x < 0.);
        }
        let sweep = crate::entity::PlayerSweep {
            held: None,
            base: 5.,
            strength: 1.,
            origin: AT - DVec3::X,
            yaw: 0.,
            owner: PlayerId::HOST,
            ratio: None,
        };
        e.player_sweep_as(e.mobs[0].aabb(), Some(0), sweep, creative);
        assert_eq!(e.mobs[1].health < 10., creative);
        assert!(e.mobs[1].refuses_hit(100.));
    }
}

#[test]
fn silent_frames_still_turn_and_invisible_stands_refuse_ordinary_damage() {
    let mut e = Entities::new(4);
    let cell = IVec3::new(0, 8, 0);
    let mut frame = Decor::structure_frame(cell, IVec3::Z, Stack::new(Item::DIAMOND, 1));
    frame.map_data = data(&[Flag::Invulnerable, Flag::Invisible, Flag::Silent]);
    e.decor.push(frame);
    let (eye, dir) = (AT + DVec3::Z * 2.0 + DVec3::Y * 0.5, -DVec3::Z);
    assert!(e.decor_ray(eye, dir, 4.).is_some());
    assert!(e.hurt_decor(eye, dir, 4., false).is_none());
    assert!(e.use_decor(eye, dir, 4., &mut Inventory::default(), 0, false).is_some());
    assert_eq!(e.decor[0].rotation, 1);
    assert!(e.hurt_decor(eye, dir, 4., true).is_some());
    assert!(e.decor[0].item.is_none());
    assert!(e.pending_sounds.is_empty());
    e.decor.clear();
    let mut stand = Decor::dispensed_stand(cell, 0.);
    stand.map_data = data(&[Flag::Invisible, Flag::NoGravity]);
    e.decor.push(stand);
    e.tick_decor(&Grid::flat(0));
    assert_eq!(e.decor[0].pos, AT);
    assert!(e.decor_ray(eye, dir, 4.).is_some());
    assert!(e.hurt_decor(eye, dir, 4., true).is_none());
    e.blast_decor(AT, 4.);
    assert_eq!(e.decor.len(), 1);
}

#[test]
fn gameplay_predicates_keep_the_flags_at_the_time_of_the_loot_roll() {
    use crate::loot_data::{Condition, NoEnv};
    let mut m = Mob::new(MobKind::Cow, AT, 0.);
    m.flags = flags(&[Flag::Silent, Flag::NoAi, Flag::CustomNameVisible]);
    m.name = StackName::new("Spot").unwrap();
    m.portal_cooldown = 23;
    let before = m.loot_view();
    m.flags.set(Flag::Silent, false);
    let after = m.loot_view();
    let predicate = Condition::parse(&serde_json::json!({
        "type":"minecraft:entity_properties","entity":"this",
        "predicate":{"nbt":"{NoAI:1b,Silent:1b,CustomNameVisible:1b,PortalCooldown:23,LeftHanded:0b}"}
    }))
    .unwrap();
    let mut rng = crate::world::loot::LootRandom::new(1);
    let mut context = crate::loot_data::Ctx::new(&NoEnv, &mut rng);
    context.this = Some(&before);
    assert!(predicate.test(&mut context));
    context.this = Some(&after);
    assert!(!predicate.test(&mut context));
}

#[test]
fn mob_flags_are_independent_of_effects_and_clear_on_a_partial_guest_snapshot() {
    let mut m = Mob::new(MobKind::Pig, AT, 0.);
    let mut guest = Mob::new(m.kind, AT, 0.);
    m.flags = flags(&[Flag::Invisible, Flag::Glowing, Flag::Silent, Flag::NoAi, Flag::LeftHanded]);
    for effect in [Effect::Invisibility, Effect::Glowing] {
        m.effects.add(effect, 0, 10);
        m.effects.remove(effect);
    }
    assert!(m.invisible() && m.glowing());
    let mut row = serde_json::json!({});
    m.write_lan_look(&mut row, true);
    guest.apply_lan_look(&row);
    assert_eq!(guest.flags, flags(&[Flag::Invisible, Flag::Glowing, Flag::Silent, Flag::LeftHanded]));
    m.flags = Flags::default();
    let mut row = serde_json::json!({});
    m.write_lan_look(&mut row, false);
    guest.apply_lan_look(&row);
    assert!(!guest.invisible() && !guest.glowing() && !guest.silent() && !guest.no_ai());
    m.effects.add(Effect::Invisibility, 0, 10);
    m.effects.add(Effect::Glowing, 0, 10);
    assert!(m.invisible() && m.glowing() && m.flags.is_empty());
}

#[test]
fn a_drop_keeps_its_pickup_and_origin_in_saves_alone() {
    use crate::entity::trident::Owner;
    let mut rng = Rng::new(11);
    let mut item = ItemEntity::new(Stack::new(Item::DIAMOND, 1), AT, DVec3::ZERO, 1., &mut rng);
    item.portal_cooldown = 23;
    item.health = 2;
    item.uuid = Uuid::random(3, 8);
    item.map_data = data(&[Flag::Glowing, Flag::NoAi, Flag::Invulnerable, Flag::Silent, Flag::NoGravity]);
    item.origin_uuid = Uuid::random(5, 88);
    item.pickup_uuid = Uuid::random(6, 3);
    item.owner = Some(PlayerId(7));
    item.thrower = Some(Owner::Mob(31));

    let save = item.serialize();
    for field in [",origin_uuid=", ",pickup_uuid=", ",by=m31", ",own=7", ",delay=20", ",pc=23"] {
        assert!(save.contains(field), "missing item field {field}");
    }
    let loaded = ItemEntity::deserialize(&save, &mut rng).unwrap();
    assert!(loaded.serialize() == save, "loading changed the saved item record");
    let guest = item.serialize_for_lan();
    assert_eq!(guest.split(',').count(), 7, "five legacy fields plus map and outline");
    let copy = ItemEntity::deserialize(&guest, &mut rng).unwrap();
    assert_eq!((copy.stack, copy.pos, copy.uuid), (item.stack, AT, item.uuid));
    assert_eq!(copy.map_data, data(&[Flag::Glowing]));
    assert!(!copy.origin_uuid.is_some() && !copy.pickup_uuid.is_some());
    assert!(copy.owner.is_none() && copy.thrower.is_none());
    assert_eq!((copy.pickup_delay, copy.portal_cooldown), (0., 0));
    assert!(item.serialize() == save, "preparing a guest record changed the saved item");
}

#[test]
fn nonliving_guest_records_keep_names_and_flags_and_accept_older_records() {
    let mut host = Entities::new(1);
    let mut guest = Entities::new(2);
    let info = data(&[Flag::Silent, Flag::Glowing, Flag::CustomNameVisible]);
    let mut item = ItemEntity::new(Stack::new(Item::DIAMOND, 1), AT, DVec3::ZERO, 0., &mut host.rng);
    let old = item.serialize();
    item.map_data = info;
    let uuid = Uuid::random(17, 53);
    item.uuid = uuid;
    let load = |s: &str| ItemEntity::deserialize(s, &mut Rng::new(1)).unwrap().map_data;
    assert_eq!(load(&old), MapData::default());
    assert_eq!(load(&item.serialize()), info);
    assert_eq!(ItemEntity::deserialize(&item.serialize_for_lan(), &mut Rng::new(1)).unwrap().uuid, uuid);
    let mut cart = Minecart::new(1, CartKind::Rideable, AT);
    cart.map_data = info;
    cart.uuid = uuid;
    cart.portal_cooldown = 12;
    assert_eq!(Minecart::deserialize(&cart.serialize()).unwrap().portal_cooldown, 12);
    let copy = Minecart::deserialize(&cart.serialize_for_lan()).unwrap();
    assert_eq!(copy.portal_cooldown, 0);
    assert_eq!((copy.map_data, copy.uuid), (info, uuid));
    let mut a = Arrow::shot(AT, DVec3::X, 0.5, true);
    a.map_data = info;
    a.uuid = uuid;
    let guest_arrow =
        Arrow::from_replica(&a.replica(), |v| Some(DVec3::new(v[0].as_f64()?, v[1].as_f64()?, v[2].as_f64()?)))
            .unwrap();
    assert_eq!((guest_arrow.map_data, guest_arrow.uuid), (info.visual(), uuid));
    host.tnt.push(PrimedTnt::new(AT, DVec3::ZERO, 1.0));
    host.spawn_xp(AT, 1);
    host.crystals.place(AT);
    host.decor.push(Decor::dispensed_stand(AT.as_ivec3(), 0.0));
    for (i, key) in host.other_targets().enumerate() {
        host.set_target_map_data(key, info, 19);
        *host.target_uuid_mut(key).unwrap() = Uuid::random(i as u64, 7);
    }
    guest.apply_replica_extras(&host.replica_extras(AT, 64.));
    guest.replace_decor(&host.decor_near(AT, 64., 64));
    for key in host.other_targets() {
        assert_eq!(guest.target_map_data(key).unwrap(), (info.visual(), 0), "{key:?}");
        assert_eq!(guest.target_uuid(key), host.target_uuid(key), "{key:?}");
    }
}

#[test]
fn glowing_invisible_bodies_only_enter_the_outline_and_visual_fire_does_not_burn() {
    let mut e = Entities::new(1);
    let maps = crate::world::maps::MapStorage::default();
    e.mobs.push(Mob::new(MobKind::Pig, AT, 0.));
    let camera = AT + DVec3::Z * 4.;
    let geometry = |e: &mut Entities| {
        let mesh = e.mesh(&maps, camera, -Vec3::Z, 64., 0., 1.);
        let visible = mesh.len() + mesh.translucent().len() + mesh.boxes().len() + mesh.skinned().len();
        let outline = mesh.glow_verts().len() + mesh.glow_boxes().len() + mesh.glow_skinned().len();
        (visible, outline)
    };
    let (body, 0) = geometry(&mut e) else { panic!("unexpected outline") };
    assert!(body > 0);
    e.mobs[0].flags = flags(&[Flag::Invisible, Flag::Glowing]);
    assert_eq!(geometry(&mut e), (0, body));
    e.mobs[0].flags = flags(&[Flag::HasVisualFire]);
    assert!(geometry(&mut e).0 > body);
    assert!(!e.mobs[0].burning);
    e.mobs.clear();
    e.decor.push(Decor::dispensed_stand(AT.as_ivec3(), 0.));
    let (body, _) = geometry(&mut e);
    assert!(body > 0);
    e.decor[0].map_data.flags = flags(&[Flag::Invisible]);
    assert_eq!(geometry(&mut e), (0, 0));
    e.decor[0].map_data.flags = flags(&[Flag::Invisible, Flag::Glowing]);
    assert_eq!(geometry(&mut e), (0, body));
}

#[test]
fn handedness_moves_the_equipped_model_and_outlines_follow_the_owner() {
    use crate::entity::equipment::Slot;
    let mut e = Entities::new(1);
    let maps = crate::world::maps::MapStorage::default();
    let mut m = Mob::new(MobKind::WitherSkeleton, AT, 0.);
    m.equipment.set(Slot::MainHand, Some(Stack::new(Item::APPLE, 1)));
    m.uuid = Uuid(1);
    e.mobs.push(m);
    let mut cart = Minecart::new(2, CartKind::Tnt, AT + DVec3::X);
    cart.uuid = Uuid(2);
    e.minecarts.push(cart);
    let camera = AT + DVec3::Z * 5.;
    let mesh = e.mesh(&maps, camera, -Vec3::Z, 64., 0., 1.);
    assert!(mesh.model_outlines().next().is_none());
    let right = mesh.held_items()[0].transform;
    e.mobs[0].flags = flags(&[Flag::Glowing, Flag::LeftHanded]);
    e.minecarts[0].map_data.flags = flags(&[Flag::Glowing]);
    let (red, green) = ([255, 0, 0], [0, 255, 0]);
    e.set_outline_colors(vec![(Uuid(1), red), (Uuid(2), green)]);
    let mesh = e.mesh(&maps, camera, -Vec3::Z, 64., 0., 1.);
    assert_eq!(mesh.held_items()[0].stack.item, Item::APPLE);
    assert!(mesh.held_items()[0].transform.w_axis.distance(right.w_axis) > 0.2);
    assert_eq!(mesh.placed_blocks().len(), 1);
    assert_eq!(mesh.model_outlines().collect::<Vec<_>>(), vec![(0, red), (1, green)]);
}

#[test]
fn invulnerable_vehicles_items_and_orbs_survive_blasts_and_direct_hits() {
    let mut e = Entities::new(5);
    e.minecarts.push(Minecart::new(1, CartKind::Rideable, AT));
    e.minecarts.push(Minecart::new(2, CartKind::Tnt, AT));
    e.items.push(ItemEntity::new(Stack::new(Item::DIAMOND, 1), AT, DVec3::ZERO, 0., &mut e.rng));
    e.spawn_xp(AT, 1);
    for key in e.other_targets() {
        e.set_target_map_data(key, data(&[Flag::Invulnerable]), 0);
    }
    e.explode(&Grid::flat(0), AT + DVec3::Y, 4.);
    assert_eq!(e.minecarts.len(), 2);
    assert!(e.minecarts[1].fuse.is_none());
    assert_eq!(e.items.len(), 1);
    assert_eq!(e.orbs.len(), 1);
    assert!(e.minecarts[0].hurt_by(false, 100.).is_none());
    assert!(e.minecarts[0].hurt_by(true, 1.).is_some());
}
