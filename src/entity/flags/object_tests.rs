use super::*;
use crate::entity::{
    Ctx, EntityEvent, MobSound, PlayerId, Target,
    objects::{Identity, Object},
    tags::Tags,
};
use crate::inventory::Stack;
use crate::item::Item;
use crate::session::PlayerSession;
use crate::world::{World, block::Block, terrain::Generator};
use glam::{DVec3, Vec3};
use serde_json::json;
use std::sync::Arc;

const AT: DVec3 = DVec3::new(8.5, 150., 8.5);
const RED: [u8; 3] = [255, 0, 0];

fn world() -> World {
    World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2)
}

fn info() -> MapData {
    let mut data = MapData { name: StackName::new("Short, lived; | map=").unwrap(), ..Default::default() };
    for flag in [Flag::Glowing, Flag::CustomNameVisible, Flag::HasVisualFire, Flag::Silent, Flag::NoGravity] {
        data.flags.set(flag, true);
    }
    data
}

fn spawn(e: &mut Entities, w: &mut World, id: &str) -> Key {
    let kind = Object::from_id(id).unwrap();
    let stack = (kind == Object::Spawner).then(|| Stack::new(Item::BREAD, 2));
    let key = e.spawn_object(w, kind, AT, stack, None).unwrap();
    match key {
        Key::Passing(Passing::Fangs(i)) => e.fangs[i].warmup = -1,
        Key::Passing(Passing::Spawner(i)) => e.item_spawners[i].age = 24,
        _ => {}
    }
    key
}

#[test]
fn flags_and_the_origin_reference_fit_together_and_accept_old_saves() {
    // The flags and name still fit alongside one pointer and a UUID in
    // 32 bytes. A traceable object also keeps its remote owner's UUID.
    assert!(size_of::<Identity>() <= 32 + size_of::<Uuid>());
    assert_eq!(size_of::<Tags>(), size_of::<usize>());
    let mut id = Identity::default();
    assert!(id.save().is_null());
    assert_eq!(Identity::load(&json!(null)), id);
    id.tags = Tags::of(["beta", "alpha", "beta"].into_iter());
    id.uuid = Uuid(7);
    let old = id.save();
    assert_eq!(old["tags"], "alpha,beta");
    assert!(old.get("flags").is_none() && old.get("custom_name").is_none());
    assert!(old.get("origin_uuid").is_none());
    assert_eq!(Identity::load(&old), id);
    id.map_data = info();
    id.origin_uuid = Uuid(17);
    assert_eq!(Identity::load(&id.save()), id);
    let look = id.with_look(json!({}));
    assert!(!Identity::from_look(&look).origin_uuid.is_some());
    assert!(look.get("origin_uuid").is_none());
    let mut bare = id;
    bare.map_data.flags.set(Flag::Glowing, false);
    let guest = bare.with_look(json!({}));
    assert!(guest.get("uuid").is_none() && guest.get("tags").is_none());
    assert_eq!(Identity::from_look(&guest).map_data, bare.map_data.visual());
}

#[test]
fn all_guest_lists_keep_looks_by_row_and_clear_them_on_legacy_rows() {
    let (mut host, mut guest, mut w) = (Entities::new(1), Entities::new(2), world());
    for id in [
        "fireball",
        "shulker_bullet",
        "snowball",
        "ender_pearl",
        "eye_of_ender",
        "splash_potion",
        "firework_rocket",
        "wither_skull",
        "dragon_fireball",
        "evoker_fangs",
        "area_effect_cloud",
        "ominous_item_spawner",
        "leash_knot",
    ] {
        spawn(&mut host, &mut w, id);
    }
    host.summon_lightning(AT, false);
    host.pearls[0].set_ticks(3);
    host.fireworks[0].shot_at_angle = true;
    let old = host.replica_extras(AT, 64.);
    assert_eq!(old["pearls"][0].as_array().unwrap().len(), 6);
    assert_eq!(old["knots"][0].as_array().unwrap().len(), 3);
    let mut internal = MapData::default();
    for flag in [Flag::Silent, Flag::NoAi, Flag::Invulnerable, Flag::NoGravity] {
        internal.flags.set(flag, true);
    }
    for key in host.object_targets(0) {
        host.set_target_map_data(key, internal, 73);
    }
    assert_eq!(host.replica_extras(AT, 64.), old, "host-only flags must keep short rows compact");
    for (i, key) in host.object_targets(0).enumerate() {
        host.set_target_map_data(key, info(), 73);
        *host.target_uuid_mut(key).unwrap() = Uuid::random(i as u64, 1);
        host.target_tags_mut(key).unwrap().add("private_tag");
    }
    let free = host.replica_extras(AT, 64.);
    assert_eq!(old["knots"], free["knots"]);
    guest.apply_replica_extras(&free);
    assert_eq!(guest.knots[0].identity.map_data, info().visual());
    assert!(!guest.knots[0].tied);
    host.knots[0].tied = true;
    let rows = host.replica_extras(AT, 64.);
    assert!(!rows.to_string().contains("private_tag"));
    guest.apply_replica_extras(&rows);
    assert_eq!(guest.object_targets(0).count(), 14);
    assert!(guest.knots[0].tied);
    assert!(guest.fireworks[0].shot_at_angle);
    assert!(guest.pearls[0].ticks() >= 2);
    assert_eq!(guest.item_spawners[0].item, Some(Stack::new(Item::BREAD, 2)));
    for key in host.object_targets(0) {
        assert_eq!(guest.target_map_data(key).unwrap().0, info().visual(), "{key:?}");
        assert_eq!(guest.target_uuid(key), host.target_uuid(key), "{key:?}");
        assert!(guest.target_tags(key).unwrap().is_empty());
    }
    guest.apply_replica_extras(&old);
    assert_eq!(guest.object_targets(0).count(), 14);
    assert!(!guest.knots[0].tied);
    for key in host.object_targets(0) {
        assert_eq!(guest.target_map_data(key).unwrap().0, MapData::default(), "{key:?}");
        assert_eq!(guest.target_uuid(key), Some(Uuid::default()));
    }
    guest.apply_replica_extras(&json!({}));
    assert_eq!(guest.object_targets(0).count(), 0);
}

#[test]
fn falling_names_follow_the_view_and_guest_outlines_use_the_hosts_uuid() {
    let (mut e, mut w) = (Entities::new(1), world());
    let i = w.summon_falling(AT, Block::SAND);
    let f = w.falling_mut(i).unwrap();
    let old = f.replica();
    assert_eq!(old.as_array().unwrap().len(), 7);
    let uuid = Uuid::random(3, 8);
    f.identity = Identity { map_data: info(), uuid, tags: Tags::of(std::iter::once("private")), ..Identity::default() };
    let row = f.replica();
    assert!(!row.to_string().contains("private"));
    w.apply_falling_snapshot(&[json!([65536, 1, 2, 3, 4, 5, 6]), row.clone()]);
    assert_eq!(w.falling_blocks().len(), 1);
    assert_eq!(w.falling_blocks()[0].look(), (info().visual(), uuid));
    let camera = AT + DVec3::Z * 5.;
    let viewer = PlayerSession::new(crate::entity::PlayerId::HOST, camera);
    let names = |e: &mut Entities, w: &World, hud| {
        e.set_name_view(w, &viewer, 0, std::iter::empty(), hud, 0.25);
        let mesh = e.mesh(&Default::default(), camera, Vec3::NEG_Z, 64., 0., 1.);
        assert!(mesh.translucent().is_empty(), "falling blocks never draw flames");
        mesh.names().iter().any(|v| !v.is_empty())
    };
    assert_eq!(names(&mut e, &w, true), cfg!(feature = "client"));
    assert!(!names(&mut e, &w, false));
    e.seen_through = Some(Key::Passing(Passing::Falling(0)));
    assert!(!names(&mut e, &w, true));
    w.apply_falling_snapshot(&[old]);
    assert_eq!(w.falling_blocks()[0].look(), Default::default());
    assert!(!names(&mut e, &w, true));
    w.apply_falling_snapshot(&vec![row; 300]);
    assert_eq!(w.falling_blocks().len(), 256);
    w.apply_falling_snapshot(&[]);
    assert!(w.falling_blocks().is_empty());
}

#[test]
fn object_names_and_outlines_are_separate_from_the_flames() {
    let mut w = world();
    let maps = crate::world::maps::MapStorage::default();
    for id in [
        "snowball",
        "wind_charge",
        "llama_spit",
        "ender_pearl",
        "eye_of_ender",
        "splash_potion",
        "firework_rocket",
        "fireball",
        "dragon_fireball",
        "wither_skull",
        "shulker_bullet",
        "evoker_fangs",
        "area_effect_cloud",
        "ominous_item_spawner",
        "leash_knot",
    ] {
        let mut e = Entities::new(1);
        let key = spawn(&mut e, &mut w, id);
        let uuid = Uuid::random(1, 8);
        *e.target_uuid_mut(key).unwrap() = uuid;
        e.set_outline_colors(vec![(uuid, RED)]);
        let draw = |e: &mut Entities, data| {
            e.set_target_map_data(key, data, 0);
            let mesh = e.mesh(&maps, AT + DVec3::Z * 5., Vec3::NEG_Z, 64., 0., 1.);
            let names = mesh.names().iter().any(|v| !v.is_empty());
            let held = mesh.model_outlines().filter(|&(_, rgb)| rgb == RED).count();
            let outline = mesh.glow_verts().len() + mesh.glow_boxes().len() + mesh.glow_skinned().len() + held;
            let visible = mesh.len() + mesh.translucent().len() + mesh.skinned().len() + mesh.boxes().len();
            (names, outline, visible)
        };
        let (names, glow, shown) = draw(&mut e, info());
        assert_eq!(names, cfg!(feature = "client") && id != "ominous_item_spawner", "{id}");
        assert_eq!(glow > 0, id != "area_effect_cloud", "{id}");
        let mut normal = info();
        normal.flags.set(Flag::HasVisualFire, false);
        let (_, plain_glow, plain) = draw(&mut e, normal);
        assert_eq!(glow, plain_glow, "flames outlined on {id}");
        let can_light =
            !matches!(id, "shulker_bullet" | "wither_skull" | "area_effect_cloud" | "fireball" | "leash_knot");
        assert_eq!(shown > plain, can_light, "{id}");
        let (names, glow, _) = draw(&mut e, MapData::default());
        assert!(!names && glow == 0, "{id}");
    }
}

#[test]
fn all_spawner_stack_models_get_the_same_outline() {
    let (mut e, mut w) = (Entities::new(1), world());
    let maps = crate::world::maps::MapStorage::default();
    let key = spawn(&mut e, &mut w, "ominous_item_spawner");
    *e.target_uuid_mut(key).unwrap() = Uuid(1);
    e.set_outline_colors(vec![(Uuid(1), RED)]);
    e.set_target_map_data(key, info(), 0);
    for (count, copies) in [(1, 1), (2, 2), (16, 2), (17, 3), (32, 3), (33, 4), (48, 4), (49, 5)] {
        e.item_spawners[0].item = Some(Stack::new(Item::BREAD, count));
        let mesh = e.mesh(&maps, AT + DVec3::Z * 8., Vec3::NEG_Z, 64., 0., 1.);
        assert_eq!(mesh.held_items().len(), copies);
        assert!(mesh.model_outlines().eq((0..copies).map(|index| (index, RED))));
    }
    e.item_spawners[0].item = None;
    let mut guest = Entities::new(2);
    guest.apply_replica_extras(&e.replica_extras(AT, 64.));
    assert_eq!(guest.item_spawners[0].item, None);
    let mesh = guest.mesh(&maps, AT + DVec3::Z * 8., Vec3::NEG_Z, 64., 0., 1.);
    assert!(mesh.held_items().is_empty());
    assert_eq!(mesh.model_outlines().count(), 0);
}

#[cfg(feature = "client")]
#[test]
fn a_picked_falling_name_is_local_to_that_view() {
    let (mut e, mut w) = (Entities::new(1), world());
    let maps = crate::world::maps::MapStorage::default();
    let mut viewer = PlayerSession::new(PlayerId::HOST, AT);
    let camera = viewer.player.eye();
    let forward = viewer.player.forward();
    let near = camera + forward.as_dvec3() * 2.25 - DVec3::Y * 0.49;
    let i = w.summon_falling(near, Block::SAND);
    w.falling_mut(i).unwrap().identity.map_data.name = StackName::new("Float").unwrap();
    let mut shows = |viewer: &PlayerSession| {
        e.set_name_view(&w, viewer, 0, std::iter::empty(), true, 0.25);
        e.mesh(&maps, camera, forward, 64., 0., 1.).names().iter().any(|part| !part.is_empty())
    };
    assert!(shows(&viewer));
    viewer.player.pos += DVec3::X * 8.;
    assert!(!shows(&viewer));
}

#[test]
fn silent_rockets_keep_the_stars_and_damage_but_never_queue_a_twinkle() {
    use crate::content::fireworks as fw;
    use crate::entity::firework::Rocket;
    let stack = fw::rocket(
        fw::Fireworks {
            flight: 1,
            explosions: vec![fw::Explosion { twinkle: true, ..fw::Explosion::default_small_ball() }],
        },
        1,
    );
    let ctx = Ctx {
        players: vec![Target::new(PlayerId::HOST, AT + DVec3::X * 2., true)],
        daylight: 1.,
        spawn_light: crate::simulation::lighting::SpawnLight::DAY,
        spawning: false,
        raining: false,
        dimension: crate::world::terrain::Dimension::Overworld,
    };
    let world = crate::physics::test_util::Grid::flat(0);
    for silent in [true, false] {
        let mut e = Entities::new(8);
        let mut r = Rocket::new(AT, &stack, None, &mut e.rng);
        r.lifetime = 0;
        r.identity.map_data.flags.set(Flag::Silent, silent);
        e.fireworks.push(r);
        let mut events = Vec::new();
        e.update_fireworks(&world, &ctx, &Default::default(), &mut events);
        assert!(e.particles.drain().any(|r| matches!(r, crate::particles::Request::Firework { .. })));
        assert!(events.iter().any(|ev| matches!(ev, EntityEvent::PlayerFirework { damage, .. } if *damage > 0.)));
        let sounds =
            events.iter().filter(|ev| matches!(ev, EntityEvent::Sound { sound: MobSound::Flight(_), .. })).count();
        assert_eq!(sounds, if silent { 0 } else { 2 });
        assert_eq!(e.firework_twinkles.is_empty(), silent);
    }
}

#[test]
fn hidden_objects_and_a_non_glowing_neighbour_are_outside_the_mask() {
    let (mut e, mut w) = (Entities::new(3), world());
    let maps = crate::world::maps::MapStorage::default();
    for _ in 0..3 {
        spawn(&mut e, &mut w, "fireball");
    }
    let key = Key::Passing(Passing::Fireball(1));
    e.set_target_map_data(key, info(), 0);
    *e.target_uuid_mut(key).unwrap() = Uuid(3);
    e.set_outline_colors(vec![(Uuid(3), RED)]);
    let camera = AT + DVec3::Z * 8.;
    let mesh = e.mesh(&maps, camera, Vec3::NEG_Z, 64., 0., 1.);
    assert_eq!(mesh.held_items().len(), 3);
    assert_eq!(mesh.model_outlines().collect::<Vec<_>>(), [(1, RED)]);
    assert!(mesh.glow_verts().is_empty());
    e.seen_through = Some(key);
    let mesh = e.mesh(&maps, camera, Vec3::NEG_Z, 64., 0., 1.);
    assert_eq!(mesh.held_items().len(), 2);
    assert!(mesh.model_outlines().next().is_none());
    assert!(mesh.names().iter().all(Vec::is_empty));
}
