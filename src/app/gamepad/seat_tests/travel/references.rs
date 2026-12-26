//! Command UUIDs can name players before a seat reaches a level.

use super::*;
use voxelcraft::agent::PermissionLevel;
use voxelcraft::waypoints::player_uuid;

#[track_caller]
fn command(g: &mut Game, line: &str) -> String {
    let reply = g.run_server_command(None, PermissionLevel::Owners, line);
    assert!(reply.errors.is_empty(), "command failed with {} errors", reply.errors.len());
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
fn a_native_bullet_keeps_its_player_target_across_a_trip_to_another_loaded_level() {
    let mut c = Couch::travelling("seat-native-target");
    // A shulker firing at a player sets the player number, without a
    // command-supplied UUID. The same state can be read from a save.
    let shot = serde_json::json!([{"pos":[11,70,9],"target":c.id.0,"steps":10,"delta":[0.5,0,0]}]);
    c.mobs.entities.load_props(&[("shulker_bullets".into(), shot.to_string())].into());
    let get = "data get entity @e[type=shulker_bullet,limit=1] Target";
    let target = command(&mut c, get);
    c.send_to_nether(SEAT);
    c.update_mobs(0.05);
    assert_eq!(command(&mut c, get), target);
    let pos = c.mobs.entities.shulker_bullets[0].pos;
    c.with_player_level(SEAT, |g| g.depart_player(SEAT, Dimension::Overworld, TripRoute::At { pos: FEET })).unwrap();
    c.resolve_player_trips();
    assert_eq!(c.level_of(SEAT), Dimension::Overworld);
    c.update_mobs(0.05);
    assert_eq!(command(&mut c, get), target);
    assert!(c.mobs.entities.shulker_bullets[0].pos.x > pos.x, "the bullet resumed steering");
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
fn a_removed_or_replaced_mob_is_forgotten_on_the_bullets_first_tick() {
    for lightning in [false, true] {
        let mut c = Couch::travelling(if lightning { "bolt-target" } else { "removed-target" });
        command(&mut c, "summon pig 2 64 2 {UUID:[I;1,2,3,4]}");
        command(&mut c, "summon shulker_bullet 11 70 9 {Owner:[I;1,2,3,4],Target:[I;1,2,3,4],Steps:10,TXD:0.5d}");
        let start = c.mobs.entities.shulker_bullets[0].pos;
        let get_owner = "data get entity @e[type=shulker_bullet,limit=1] Owner";
        let owner = command(&mut c, get_owner);
        if lightning {
            command(&mut c, "summon lightning_bolt 2 64 2");
        } else {
            // A removal between ticks leaves a cached local number.
            c.mobs.entities.mobs.clear();
        }
        c.update_mobs(0.05);
        if lightning {
            assert_eq!(c.mobs.entities.mobs[0].kind, voxelcraft::entity::MobKind::ZombifiedPiglin);
        }
        let bullet = &c.mobs.entities.shulker_bullets[0];
        assert_eq!(bullet.pos.x, start.x, "the bullet did not steer");
        assert!(bullet.pos.y < start.y);
        assert_eq!(command(&mut c, get_owner), owner);
        let forgotten = "execute unless data entity @e[type=shulker_bullet,limit=1] Target";
        assert_eq!(command(&mut c, forgotten), "Test passed");
        command(&mut c, "summon cow 4 64 2 {UUID:[I;1,2,3,4]}");
        c.update_mobs(0.05);
        let origin = "execute as @e[type=shulker_bullet] on origin if entity @s[type=cow]";
        assert!(command(&mut c, origin).starts_with("Test passed"));
        assert_eq!(command(&mut c, forgotten), "Test passed");
        assert_eq!(c.mobs.entities.shulker_bullets[0].pos.x, start.x);
    }
}

#[test]
fn a_dying_target_falls_out_of_steering_before_it_leaves_the_level() {
    let mut c = Couch::travelling("dying-target");
    command(&mut c, "summon cow 2 64 2 {UUID:[I;1,2,3,4]}");
    command(&mut c, "summon shulker_bullet 11 70 9 {Owner:[I;1,2,3,4],Target:[I;1,2,3,4],Steps:10,TXD:0.5d}");
    let start = c.mobs.entities.shulker_bullets[0].pos;
    let get_target = "data get entity @e[type=shulker_bullet,limit=1] Target";
    let target = command(&mut c, get_target);
    command(&mut c, "kill @e[type=cow]");
    c.update_mobs(0.05);
    let bullet = &c.mobs.entities.shulker_bullets[0];
    assert!(bullet.pos.y < start.y && bullet.pos.x == start.x);
    assert_eq!(command(&mut c, get_target), target);
    assert!(
        command(&mut c, "execute as @e[type=shulker_bullet] on origin if entity @s[type=cow]").contains("Test passed")
    );
    c.mobs.entities.remove_targets(vec![voxelcraft::entity::targets::Key::Mob(0)]);
    c.update_mobs(0.05);
    assert_eq!(command(&mut c, "execute unless data entity @e[type=shulker_bullet,limit=1] Target"), "Test passed");
}

#[test]
fn a_held_level_can_supply_a_target_and_frozen_or_inactive_bullets_wait() {
    let mut c = Couch::travelling("held-target");
    c.send_to_nether(SEAT);
    command(&mut c, "summon marker 1 70 1 {UUID:[I;1,2,3,4]}");
    command(&mut c, "execute in the_nether run summon shulker_bullet 11 70 9 {Target:[I;1,2,3,4]}");
    let get = "execute in the_nether run data get entity @e[type=shulker_bullet,limit=1] Target";
    let original = command(&mut c, get);
    c.tick();
    assert_eq!(command(&mut c, get), original, "the Overworld was held aside during the Nether tick");
    command(&mut c, "kill @e[type=marker]");
    c.tick_rate.set_frozen(true);
    c.tick();
    assert_eq!(command(&mut c, get), original);
    c.tick_rate.set_frozen(false);
    let i = c.level_index(Dimension::Nether).unwrap();
    c.with_level(i, |g| {
        g.world.set_simulation_players([]);
        let pos = g.mobs.entities.shulker_bullets[0].pos;
        assert!(!g.world.is_entity_ticking(pos.floor().as_ivec3()));
        g.update_mobs(0.05);
        assert_eq!(g.mobs.entities.shulker_bullets[0].pos, pos);
    });
    assert_eq!(command(&mut c, get), original);
    c.tick();
    assert!(!c.run_server_command(None, PermissionLevel::Owners, get).errors.is_empty());
    assert_eq!(c.levels[i].entities.shulker_bullets.len(), 1);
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

#[test]
fn a_level_past_empty_time_waits_for_a_player_before_forgetting_the_target() {
    let mut c = Couch::travelling("empty-target");
    let i = c.level_index(Dimension::Nether).unwrap();
    command(&mut c, "execute in the_nether run summon marker 1 70 1 {UUID:[I;1,2,3,4]}");
    command(&mut c, "summon shulker_bullet 11 70 9 {Tags:[here],Target:[I;1,2,3,4]}");
    command(&mut c, "execute in the_nether run summon shulker_bullet 11 70 9 {Tags:[away],Target:[I;4,3,2,1]}");
    let here = "data get entity @e[tag=here,limit=1] Target";
    let get = "execute in the_nether run data get entity @e[tag=away,limit=1] Target";
    let marker = command(&mut c, here);
    let original = command(&mut c, get);
    c.levels[i].empty.0 = voxelcraft::world::tickets::EMPTY_TIME;
    c.tick();
    assert!(!c.levels[i].empty.running());
    assert_eq!(command(&mut c, here), marker, "the inactive level still has its marker");
    assert_eq!(command(&mut c, get), original);
    c.send_to_nether(SEAT);
    c.tick();
    assert!(c.levels[i].empty.running());
    assert_eq!(c.levels[i].entities.shulker_bullets.len(), 1);
    assert!(!c.run_server_command(None, PermissionLevel::Owners, get).errors.is_empty());
}
