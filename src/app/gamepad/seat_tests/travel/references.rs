//! Command UUIDs can name players before a seat reaches a level.

use super::*;
use voxelcraft::agent::PermissionLevel;
use voxelcraft::waypoints::player_uuid;

#[track_caller]
fn command(g: &mut Game, line: &str) -> String {
    let reply = g.run_server_command(None, PermissionLevel::Owners, line);
    assert!(reply.errors.is_empty(), "{line}: {:?}", reply.errors);
    reply.feedback.join("\n")
}

#[test]
fn a_travelling_seat_takes_its_item_on_arrival_and_owns_shots_in_both_levels() {
    let mut c = Couch::travelling("seat-refs");
    let seat = player_uuid(SEAT);
    let id = c.id;
    let i = c.level_index(Dimension::Nether).unwrap();
    c.depart_player(SEAT, Dimension::Nether, TripRoute::At { pos: FEET });
    command(&mut c, &format!("summon arrow 8 70 9 {{Owner:'{seat}',NoGravity:1b}}"));
    command(&mut c, &format!("summon ender_pearl 9 70 9 {{Owner:'{seat}',NoGravity:1b}}"));
    for summon in [
        format!("item 4.5 64 6.5 {{Item:{{id:'minecraft:bread'}},Owner:'{seat}'}}"),
        format!("area_effect_cloud 10 70 9 {{Owner:'{seat}'}}"),
        format!("shulker_bullet 11 70 9 {{Target:'{seat}',Steps:10,TXD:0.5d}}"),
    ] {
        command(&mut c, &format!("execute in the_nether run summon {summon}"));
    }
    c.update_mobs(0.05);
    assert_eq!(c.mobs.entities.arrows[0].owner, None);
    assert_eq!(c.mobs.entities.pearls[0].owner, None);
    assert_eq!(c.levels[i].entities.items[0].owner, None);
    assert_eq!(c.levels[i].entities.clouds[0].owner, None);
    let start = c.levels[i].entities.shulker_bullets[0].pos;
    c.resolve_player_trips();
    assert_eq!(c.level_of(SEAT), Dimension::Nether);
    c.tick();
    assert_eq!(c.session().inventory.get(0), Some(Stack::new(Item::BREAD, 1)));
    assert!(c.levels[i].entities.items.is_empty());
    assert_eq!(c.levels[i].entities.clouds[0].owner, Some(id));
    assert!(c.levels[i].entities.shulker_bullets[0].pos.x > start.x, "the bullet steered on its first tick");
    assert_eq!(c.mobs.entities.arrows[0].owner, Some(id));
    assert_eq!(c.mobs.entities.pearls[0].owner, Some(id));
}

#[test]
fn only_a_missing_bullet_target_is_forgotten_on_a_running_tick() {
    let mut c = Couch::travelling("seat-targets");
    c.send_to_nether(SEAT);
    command(&mut c, "execute in the_nether run summon marker 10 70 9 {UUID:[I;1,2,3,4]}");
    for (tag, target) in [
        ("seat", format!("'{}'", player_uuid(SEAT))),
        ("marker", "[I;1,2,3,4]".into()),
        ("missing", "[I;4,3,2,1]".into()),
    ] {
        command(&mut c, &format!("summon shulker_bullet 11 70 9 {{Tags:[{tag}],Target:{target}}}"));
    }
    let get = |g: &mut Game, tag: &str| {
        g.run_server_command(None, PermissionLevel::Owners, &format!("data get entity @e[tag={tag},limit=1] Target"))
    };
    let missing = get(&mut c, "missing");
    assert!(missing.errors.is_empty() && !missing.feedback.is_empty());
    c.update_mobs(0.05);
    assert!(!get(&mut c, "missing").errors.is_empty());
    for tag in ["seat", "marker"] {
        assert!(get(&mut c, tag).errors.is_empty(), "a target in another level still exists: {tag}");
    }
    // Once a running tick sees no such player, a later arrival must
    // not make the bullet resume chasing them.
    c.with_player_level(SEAT, |g| g.depart_player(SEAT, Dimension::Overworld, TripRoute::At { pos: FEET })).unwrap();
    c.update_mobs(0.05);
    assert!(!get(&mut c, "seat").errors.is_empty());
    c.resolve_player_trips();
    assert_eq!(c.level_of(SEAT), Dimension::Overworld);
    c.update_mobs(0.05);
    assert!(!get(&mut c, "seat").errors.is_empty());
    assert_eq!(c.mobs.entities.shulker_bullets.len(), 3);
}

#[test]
fn a_seat_checks_the_tridents_owner_before_the_entity_tick() {
    let mut c = Couch::travelling("trident-refs");
    let host = player_uuid("Host");
    c.session.profile_uuid = host;
    c.credits = Some(0.);
    command(&mut c, &format!("summon trident 4.5 64 6.5 {{Owner:'{host}',pickup:1b,inGround:1b}}"));
    assert_eq!(c.mobs.entities.tridents[0].owner, None);
    c.credits = None;
    c.tick_other_players(0.05);
    assert_eq!(c.mobs.entities.tridents.len(), 1, "the host has returned");
    assert!(c.session().inventory.get(0).is_none());
    // Unlike a dropped item, a trident with no present owner is free
    // for anyone to take (ThrownTrident.playerTouch).
    c.credits = Some(0.);
    c.tick_other_players(0.05);
    assert!(c.mobs.entities.tridents.is_empty());
    assert_eq!(c.session().inventory.get(0).unwrap().item, voxelcraft::weapons::TRIDENT);
}

#[test]
fn a_restored_cloud_finds_the_host_after_the_credits() {
    let mut c = Couch::travelling("host-refs");
    c.session.profile_uuid = player_uuid("Host");
    c.credits = Some(0.);
    let host = c.session.profile_uuid;
    command(&mut c, &format!("summon area_effect_cloud 40 70 9 {{Owner:'{host}'}}"));
    c.update_mobs(0.05);
    assert_eq!(c.mobs.entities.clouds[0].owner, None);
    c.world.unload_test_column(IVec2::X);
    c.update_mobs(0.05);
    assert!(c.mobs.entities.clouds.is_empty());
    c.credits = None;
    c.world.load_test_column(IVec2::X, 63);
    c.update_mobs(0.05);
    assert_eq!(c.mobs.entities.clouds[0].owner, Some(PlayerId::HOST));
}
