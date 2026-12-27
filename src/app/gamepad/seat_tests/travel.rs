//! v1.15. A desktop host, a real controller seat with scripted presses,
//! and a CLI player driven over the JSON-lines socket.

use glam::{DVec3, IVec2};
use serde_json::Value;
use voxelcraft::world::utilities::respawn_anchor;

use super::*;
use crate::app::dimension::Arrival;
use crate::app::guest_travel::{Place, TripRoute};
use crate::app::server::tests::{cli_request, start_cli_request, start_test_server};
use crate::world::end;

mod references;
mod shriekers;
mod vehicles;

const FEET: DVec3 = DVec3::new(4.5, 64.0, 6.5);
const SEAT: &str = "Player2";
const CLI: &str = "Agent";

#[test]
fn the_hosts_profile_is_reserved_when_seats_and_cli_players_join() {
    let mut c = Couch::new("host-name");
    c.lan.profile = "Player3".into();
    assert!(c.find_agent("Player3").is_err());
    assert_eq!(c.join_pad(None).unwrap(), "Player4");
    assert!(!c.agents.players.contains_key("Player3"));
}

/// Identical ground in the two worlds makes a click at the wrong chest
/// or a block edit in the wrong world detectable.
fn flat(world: &mut World, center: IVec2) {
    *world = World::new_headless(world.generator.clone(), Default::default(), 4);
    for x in -1..=1 {
        for z in -1..=1 {
            world.load_test_column(center + IVec2::new(x, z), 63);
        }
    }
}

impl Couch {
    fn travelling(test: &str) -> Self {
        let mut c = Self::new(test);
        assert!(c.keeps_levels());
        c.allow_commands = true;
        c.agents.cheats = true;
        c.gamerules.set("spawn_mobs", "false").unwrap();
        flat(&mut c.world, IVec2::ZERO);
        c.world_spawn = CELL;
        c.session.player.pos = FEET + DVec3::X * 3.0;
        c.session().player.pos = FEET;
        let i = c.open_level(Dimension::Nether);
        flat(&mut c.levels[i].world, IVec2::ZERO);
        c
    }

    fn level_of(&self, name: &str) -> Dimension {
        match self.place_of(name) {
            Some(Place::Here) => self.dimension,
            Some(Place::Level(i)) => self.levels[i].dimension,
            place => panic!("{name} at {place:?}"),
        }
    }

    #[track_caller]
    fn cli(&mut self, command: &str) -> Value {
        let reply = cli_request(self, command);
        assert_eq!(reply["ok"], true, "{command}: {reply}");
        reply
    }

    fn send_to_nether(&mut self, who: &str) {
        self.run_console_command(&format!("execute in the_nether run tp {who} 4.5 64 6.5"));
        self.resolve_player_trips();
        assert_eq!(self.level_of(who), Dimension::Nether);
        assert_eq!(self.dimension, Dimension::Overworld);
        self.with_player_level(who, |g| {
            let p = &mut g.agents.players.get_mut(who).unwrap().agent.session.player;
            assert_eq!(p.pos, FEET);
            let to = (CELL.as_dvec3() + DVec3::splat(0.5) - p.eye()).normalize();
            (p.yaw, p.pitch) = (to.z.atan2(to.x) as f32, to.y.asin() as f32);
        })
        .unwrap();
    }

    fn use_away(&mut self) {
        self.press_pad(false, true);
        self.press_pad(false, false);
        // The first level to run must leave the presses for their owner.
        self.drive_pads(0.05);
        assert_eq!(self.pads.seats[0].presses.len(), 2);
        self.with_player_level(SEAT, |g| g.drive_pads(0.05)).unwrap();
        assert!(self.pads.seats[0].presses.is_empty());
    }
}

#[test]
fn a_wither_blast_reaches_the_seat_and_cli_shields_in_their_own_level() {
    use voxelcraft::session::{hands::SHIELD_DELAY, stats::Custom};
    use voxelcraft::simulation::difficulty::Difficulty;

    let mut c = Couch::travelling("away-blast");
    c.difficulty = Difficulty::Normal;
    c.session.set_mode(GameMode::Survival);
    c.cli("observe");
    for name in [SEAT, CLI] {
        c.send_to_nether(name);
        c.with_player_level(name, |g| {
            let a = &mut g.agents.players.get_mut(name).unwrap().agent;
            a.set_mode(GameMode::Survival);
            a.player.yaw = 0.0;
            a.inventory.offhand = Some(Stack::new(Item::SHIELD, 1));
        })
        .unwrap();
    }
    c.press_pad(false, true);
    let ticks = SHIELD_DELAY + 1;
    let reply = start_cli_request(&mut c, &format!("block {ticks}"));
    c.with_player_level(SEAT, |g| {
        for _ in 0..ticks {
            g.drive_pads(0.05);
            g.tick_agents();
        }
        for name in [SEAT, CLI] {
            assert!(g.agents.players[name].agent.blocking(), "{name}");
        }
        let center = FEET + DVec3::X * 2.0;
        g.wither_explode(center, 2.0, false, None, false);
        assert_eq!([SEAT, CLI].map(|name| g.agents.players[name].agent.vitals.health), [20.0; 2]);
        for name in [SEAT, CLI] {
            let a = &g.agents.players[name].agent;
            assert_eq!(a.stats.get(Custom::DamageBlockedByShield), 115, "{name}");
            assert_eq!(a.inventory.offhand.unwrap().damage, 12, "{name}");
            assert!(a.player.vel.x < 0.0, "{name}");
        }
    })
    .unwrap();
    assert_eq!(reply()["ok"], true);
    assert_eq!(c.session.vitals.health, 20.0);
    assert_eq!(c.session.player.vel, DVec3::ZERO);
}

#[test]
fn presses_look_container_and_dialog_go_to_the_seats_level() {
    let mut c = Couch::travelling("away-input");
    c.send_to_nether(SEAT);
    let i = c.level_index(Dimension::Nether).unwrap();
    let chest = |w: &mut World, item| {
        assert!(w.set_block(CELL, Block::CHEST));
        assert!(w.set_chest_slot(CELL, 0, Some(Stack::new(item, 3))));
    };
    chest(&mut c.world, Item::COAL);
    chest(&mut c.levels[i].world, Item::DIAMOND);
    c.use_away();
    assert_eq!(c.menu(), Some(Menu::items(Tab::Chest(CELL))));
    assert!(!c.inventory_open);
    c.update_container_viewers();
    c.with_level(i, |g| g.update_container_viewers());
    assert_eq!(c.world.chest_viewers(CELL), 0);
    assert_eq!(c.levels[i].world.chest_viewers(CELL), 1);
    // The cursor starts on the hotbar. Up six rows to the first slot.
    for _ in 0..6 {
        c.press(Nav::Up);
    }
    c.pad_slot_key(SEAT, SlotKey::SwapOffhand);
    assert_eq!(c.session().inventory.offhand, Some(Stack::new(Item::DIAMOND, 3)));
    c.pad_slot_key(SEAT, SlotKey::SwapOffhand);
    c.press(Nav::A);
    assert_eq!(c.session().inventory.cursor, Some(Stack::new(Item::DIAMOND, 3)));
    assert_eq!(c.levels[i].world.chest_slot(CELL, 0), None);
    assert_eq!(c.world.chest_slot(CELL, 0), Some(Stack::new(Item::COAL, 3)));
    // Hold A across two empty slots. The release shares the stack
    // between them and leaves one item to settle when the dialog opens.
    for nav in [Nav::Right, Nav::A, Nav::Right] {
        c.pad_nav(SEAT, nav);
    }
    c.pad_drag_end(SEAT);
    assert_eq!(c.session().inventory.cursor, Some(Stack::new(Item::DIAMOND, 1)));
    for slot in [1, 2] {
        assert_eq!(c.levels[i].world.chest_slot(CELL, slot), Some(Stack::new(Item::DIAMOND, 1)));
        assert_eq!(c.world.chest_slot(CELL, slot), None);
    }
    let id = c.id;
    c.run_console_command(&format!("dialog show {SEAT} {}", notice("travel:away")));
    c.pad_screens_frame();
    assert_eq!(c.menu(), Some(Menu::Screens));
    assert!(c.session().inventory.cursor.is_none());
    assert!(!c.game.as_ref().unwrap().menu.is_open());
    c.press(Nav::Down);
    c.press(Nav::A);
    assert_eq!(c.menu(), None);
    let answer = Answer { player: id, dialog: None, id: "travel:away".into(), payload: None };
    assert_eq!(c.take_dialog_answers(), [answer]);
    let (host, before) = (c.session.player.yaw, c.session().player.yaw);
    c.pads.seats[0].held.look = Vec2::X;
    c.turn_pads(0.05);
    assert_ne!(c.session().player.yaw, before);
    assert_eq!(c.session.player.yaw, host);
    c.press_pad_hotbar(true);
    c.tick();
    assert_eq!(c.bot_anywhere(id).unwrap().agent.selected, 1);
    c.tick();
    assert_eq!(c.bot_anywhere(id).unwrap().agent.selected, 1, "one press, once");
}

#[test]
fn a_controller_runs_a_dialog_command_in_its_own_level_then_travels_back() {
    let mut c = Couch::travelling("away-dialog-command");
    c.send_to_nether(SEAT);
    let id = c.id;
    let host = c.session.player.pos;
    for command in ["/setblock 4 64 4 chest", "/tp @s Host"] {
        let action = json!({"label":"OK", "action":{"type":"run_command","command":command}});
        c.show(id, json!({"type":"minecraft:notice","title":"Travel","action":action}));
        assert_eq!(c.menu(), Some(Menu::Screens));
        // Choose the action, then accept the command warning.
        for nav in [Nav::Down, Nav::A, Nav::Down, Nav::A] {
            c.press(nav);
        }
        assert_eq!(c.menu(), None);
        let i = c.level_index(Dimension::Nether).unwrap();
        assert_eq!(c.levels[i].world.get_block(CELL).map(|b| b.base()), Some(Block::CHEST));
        assert_eq!(c.world.get_block(CELL), Some(Block::AIR));
    }
    assert!(matches!(c.place_of(SEAT), Some(Place::Trip(_))));
    c.resolve_player_trips();
    assert_eq!(c.level_of(SEAT), Dimension::Overworld);
    assert_eq!(c.session().player.pos, host);
}

#[test]
fn melee_attacks_cannot_hit_a_host_at_the_same_position_in_another_level() {
    use voxelcraft::session::combat::{JabReach, Smash};
    let mut c = Couch::travelling("away-attack");
    c.cli("observe");
    c.send_to_nether(SEAT);
    c.send_to_nether(CLI);
    c.lan.pvp = true;
    assert!(c.lan.host.is_some());
    let target = FEET + DVec3::X;
    c.session.set_mode(GameMode::Survival);
    c.session.player.pos = target;
    c.session.player.vel = DVec3::ZERO;
    let health = c.session.vitals.health;
    c.with_player_level(SEAT, |g| {
        let id = g.agents.players[SEAT].id;
        let other = &mut g.agents.players.get_mut(CLI).unwrap().agent.session;
        other.set_mode(GameMode::Survival);
        other.player.pos = target;
        other.player.vel = DVec3::ZERO;
        let before = other.vitals.health;
        let hit = Smash {
            cue: voxelcraft::weapons::Cue::SmashHeavy,
            at: FEET,
            wind_burst: None,
            knockback: Some((FEET, true)),
            target_player: None,
            wind_multiplier: 0.0,
        };
        g.smash_players(id, &hit);
        assert!(g.agents.players[CLI].agent.session.player.vel.x > 0.0);
        let item = voxelcraft::weapons::spear(crate::item::Tier::Iron);
        let jab = JabReach {
            from: FEET + DVec3::Y,
            span: DVec3::X * 3.0,
            margin: 0.0,
            damage: 4.0,
            strength: 1.0,
            origin: FEET,
            yaw: -90.0,
            item,
            slot: 0,
            hit: false,
            broken: false,
        };
        let attacker = crate::app::lan::PlayerRef::Agent(SEAT.to_owned());
        g.agents.players.get_mut(SEAT).unwrap().agent.session.inventory.slots[0] = None;
        g.finish_spear(&attacker, crate::app::hands::Spear::Jab(jab));
        assert_eq!(g.agents.players[CLI].agent.session.vitals.health, before, "stale reach from an empty slot");
        g.agents.players.get_mut(SEAT).unwrap().agent.session.inventory.slots[0] = Some(Stack::new(item, 1));
        g.finish_spear(&attacker, crate::app::hands::Spear::Jab(jab));
        assert!(g.agents.players[CLI].agent.session.vitals.health < before);
    })
    .unwrap();
    assert_eq!(c.session.vitals.health, health);
    assert_eq!(c.session.player.vel, DVec3::ZERO);
}

#[test]
fn two_seats_can_walk_place_and_drop_at_the_same_coordinates_in_different_levels() {
    let mut c = Couch::travelling("away-two-controllers");
    c.send_to_nether(SEAT);
    let other = c.join_pad(None).unwrap();
    let i = c.level_index(Dimension::Nether).unwrap();
    let placed = CELL + IVec3::Z;
    let aim = c.session().player.yaw;
    let pitch = c.session().player.pitch;
    for (name, block) in [(SEAT, Block::DIRT), (other.as_str(), Block::COBBLESTONE)] {
        c.with_player_level(name, |g| {
            assert!(g.world.set_block(CELL, Block::STONE));
            let a = &mut g.agents.players.get_mut(name).unwrap().agent;
            a.set_mode(GameMode::Survival);
            a.session.inventory.slots[0] = Some(Stack::new(block, 3));
            let p = &mut a.session.player;
            (p.pos, p.yaw, p.pitch) = (FEET, aim, pitch);
        })
        .unwrap();
    }
    for seat in &mut c.pads.seats {
        seat.presses.extend([Press::UseDown, Press::UseUp]);
    }
    c.tick();
    assert_eq!(c.world.get_block(placed), Some(Block::COBBLESTONE));
    assert_eq!(c.levels[i].world.get_block(placed), Some(Block::DIRT));
    let mut pressed = c.pads.seats.iter_mut();
    pressed.next().unwrap().presses.push(Press::DropOne);
    pressed.next().unwrap().presses.push(Press::SwapHands);
    c.tick();
    assert_eq!(c.session().inventory.slots[0], Some(Stack::new(Block::DIRT, 1)));
    assert_eq!(c.levels[i].entities.items[0].stack, Stack::new(Block::DIRT, 1));
    assert!(c.mobs.entities.items.is_empty());
    assert_eq!(c.agents.players[&other].agent.session.inventory.offhand, Some(Stack::new(Block::COBBLESTONE, 2)));
    c.session().player.yaw = 0.0;
    c.pads.seats[0].held.walk = Vec2::Y;
    c.tick();
    assert!(c.session().player.pos.x > FEET.x);
    assert_eq!(c.agents.players[&other].agent.session.player.pos, FEET);
}

#[test]
fn cli_observations_commands_clicks_and_timed_replies_use_the_agents_level() {
    let mut c = Couch::travelling("away-agent");
    c.agents.cheats = false;
    assert_eq!(cli_request(&mut c, "dimension nether")["ok"], false);
    assert!(c.place_of(CLI).is_none(), "refusal doesn't activate a profile");
    c.agents.cheats = true;
    assert_eq!(c.cli("observe")["state"]["dimension"], "overworld");
    c.cli("dimension nether");
    assert_eq!(cli_request(&mut c, "observe")["ok"], false, "between levels");
    assert!(matches!(c.place_of(CLI), Some(Place::Trip(_))));
    assert_eq!(c.cli("players")["players"][0]["dimension"], "nether");
    c.resolve_player_trips();
    assert_eq!(c.cli("observe")["state"]["dimension"], "nether");
    c.cli("tp @s 4.5 64 6.5");
    c.cli("setblock 4 64 4 chest");
    let i = c.level_index(Dimension::Nether).unwrap();
    assert!(c.levels[i].world.set_chest_slot(CELL, 0, Some(Stack::new(Item::DIAMOND, 3))));
    assert_eq!(c.world.get_block(CELL), Some(Block::AIR));
    c.cli("look -90 -30");
    c.cli("slot menu shift 0");
    assert_eq!(c.levels[i].world.chest_slot(CELL, 0), None);
    let players = c.cli("players");
    let players = players["players"].as_array().unwrap();
    assert_eq!(players.len(), 2);
    assert_eq!((&players[0]["name"], &players[0]["dimension"]), (&json!(CLI), &json!("nether")));
    assert_eq!((&players[1]["name"], &players[1]["dimension"]), (&json!(SEAT), &json!("overworld")));
    let reply = start_cli_request(&mut c, "wait 2");
    c.tick();
    assert_eq!(c.levels[i].players[CLI].agent.remaining, 1);
    c.tick();
    assert_eq!(reply()["state"]["dimension"], "nether");
    c.cli("tp @s Player2");
    c.resolve_player_trips();
    assert_eq!(c.cli("observe")["state"]["dimension"], "overworld");
    let seat = c.session().player.pos;
    assert_eq!(c.agents.players[CLI].agent.session.player.pos, seat);
}

#[test]
fn an_explicit_cli_destination_wins_over_personal_and_shared_spawns_elsewhere() {
    let mut c = Couch::travelling("explicit-overworld");
    c.cli("observe");
    c.agents.players.get_mut(CLI).unwrap().agent.session.set_spawn_point(Dimension::Nether, CELL, [0.0; 2]);
    c.send_to_nether(CLI);
    c.cli("dimension overworld");
    assert_eq!(c.player_trips[0].route, TripRoute::SharedSpawn);
    c.resolve_player_trips();
    assert_eq!(c.level_of(CLI), Dimension::Overworld);
    c.world_spawn_dimension = Dimension::End;
    c.send_to_nether(CLI);
    c.cli("dimension overworld");
    let TripRoute::At { pos } = c.player_trips[0].route else { panic!("expected the Overworld's initial spawn") };
    c.world.load_ground_now(pos.as_ivec3(), 0);
    c.resolve_player_trips();
    assert_eq!(c.level_of(CLI), Dimension::Overworld);
    assert_eq!(c.agents.players[CLI].agent.session.player.pos, pos);
    assert_eq!(c.agents.players[CLI].agent.session.personal_spawn_dimension(), Some(Dimension::Nether));
}

#[test]
fn a_seats_death_screen_uses_its_bed_then_its_charged_anchor_in_another_level() {
    let mut c = Couch::travelling("away-respawn");
    assert!(c.world.place_colored_bed(CELL, IVec3::X, crate::color::DyeColor::Red));
    c.session().spawn_bed = Some(CELL);
    c.send_to_nether(SEAT);
    let die = |c: &mut Couch| {
        c.run_console_command("kill Player2");
        assert!(c.session().vitals.is_dead());
        c.with_player_level(SEAT, |g| g.drive_pads(0.05)).unwrap();
        assert!(matches!(c.menu(), Some(Menu::Death { .. })));
        c.client_ticks += 20;
        c.press(Nav::A);
        assert!(matches!(c.place_of(SEAT), Some(Place::Trip(_))));
        c.resolve_player_trips();
        c.with_player_level(SEAT, |g| g.drive_pads(0.05)).unwrap();
        assert_eq!(c.menu(), None);
        assert!(!c.session().vitals.is_dead());
    };
    die(&mut c);
    assert_eq!(c.level_of(SEAT), Dimension::Overworld);
    assert_eq!(c.session().spawn_bed, Some(CELL));
    assert!(c.session().player.pos.distance(CELL.as_dvec3()) < 3.5);
    let i = c.level_index(Dimension::Nether).unwrap();
    assert!(c.levels[i].world.set_block(CELL, respawn_anchor(2)));
    c.send_to_nether(SEAT);
    c.use_away();
    assert_eq!(c.session().spawn_anchor, Some(CELL));
    assert_eq!(c.session().spawn_bed, None);
    c.run_console_command("tp Player2 Host");
    c.resolve_player_trips();
    assert_eq!(c.level_of(SEAT), Dimension::Overworld);
    die(&mut c);
    assert_eq!(c.level_of(SEAT), Dimension::Nether);
    assert_eq!(c.levels[i].world.get_block(CELL), Some(respawn_anchor(1)));
    assert_eq!(c.session().respawns, 2);
    assert_eq!(c.session.respawns, 0);
}

#[test]
fn a_cli_respawn_waits_for_its_level_and_passes_an_empty_anchor() {
    let mut c = Couch::travelling("away-agent-respawn");
    c.cli("observe");
    c.send_to_nether(CLI);
    let i = c.level_index(Dimension::Nether).unwrap();
    assert!(c.levels[i].world.set_block(CELL, respawn_anchor(1)));
    c.cli("place");
    assert_eq!(c.levels[i].players[CLI].agent.session.spawn_anchor, Some(CELL));
    assert_eq!(c.cli("observe")["state"]["spawn_anchor"], json!(CELL.to_array()));
    c.cli("tp @s Host");
    c.resolve_player_trips();
    c.run_console_command("kill Agent");
    let reply = start_cli_request(&mut c, "respawn");
    assert!(matches!(c.place_of(CLI), Some(Place::Trip(_))));
    c.resolve_player_trips();
    c.with_level(i, |g| g.tick_agents());
    let revived = reply();
    assert_eq!(revived["state"]["dimension"], "nether");
    assert_eq!(revived["state"]["dead"], false);
    assert_eq!(c.levels[i].world.get_block(CELL), Some(respawn_anchor(0)));
    c.run_console_command("kill Agent");
    let reply = start_cli_request(&mut c, "respawn");
    c.resolve_player_trips();
    c.tick_agents();
    let revived = reply();
    assert_eq!(revived["state"]["dimension"], "overworld");
    assert_eq!(revived["state"]["dead"], false);
    assert_eq!(c.agents.players[CLI].agent.session.spawn_anchor, None);
}

#[test]
fn a_host_trip_leaves_the_overworld_night_to_its_own_players() {
    let mut c = Couch::travelling("away-night");
    assert!(c.world.place_colored_bed(CELL, IVec3::X, crate::color::DyeColor::Red));
    c.cli("tp 4.5 64 6.5");
    c.cli("look -90 -30");
    let seat = c.session().player.pos;
    assert!(c.switch_dimension(Dimension::Nether, Arrival::Command { pos: FEET }));
    assert!(!c.update_arrival());
    assert_eq!(c.level_of(SEAT), Dimension::Overworld);
    assert_eq!(c.session().player.pos, seat);
    assert_eq!(c.level_of(CLI), Dimension::Overworld);
    c.day_time = 0.75;
    c.day_count = 3;
    let asleep = c.cli("sleep");
    assert_eq!(asleep["state"]["sleeping"], true);
    assert_eq!(asleep["state"]["spawn_bed"], json!(CELL.to_array()));
    // Only the agent counts. The controller is unplugged, the host away.
    for _ in 0..100 {
        c.tick();
    }
    assert_eq!(c.day_count, 3);
    assert_eq!(c.cli("observe")["state"]["sleeping"], true);
    c.tick();
    assert_eq!(c.day_count, 4);
    assert_eq!(c.cli("observe")["state"]["sleeping"], false);
    assert_eq!(c.dimension, Dimension::Nether);
}

/// Resolving a host portal inside the host's level tick used to skip
/// earlier levels going one way and run them twice coming back.
#[test]
fn each_player_ticks_once_on_the_tick_the_host_changes_dimension() {
    use crate::world::portal::PortalKind;
    let mut c = Couch::travelling("away-host-portal");
    c.session.set_mode(GameMode::Creative);
    c.cli("observe");
    let response = start_cli_request(&mut c, "wait 3");
    for (to, remaining) in [(Dimension::Nether, 2), (Dimension::Overworld, 1)] {
        let entry = IVec3::new(1, 64, 1);
        c.session.player.pos = entry.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        c.portal = Default::default();
        c.portal_cooldown = 0.0;
        c.portal.enter(PortalKind::Nether, entry);
        c.press_pad_hotbar(true);
        c.tick();
        assert_eq!(c.dimension, to);
        assert_eq!(c.level_of(CLI), Dimension::Overworld);
        assert_eq!(c.level_of(SEAT), Dimension::Overworld);
        c.with_player_level(CLI, |g| {
            assert_eq!(g.agents.players[CLI].agent.remaining, remaining);
            assert_eq!(g.agents.players[SEAT].agent.selected, 3 - remaining as usize);
        })
        .unwrap();
        assert!(!c.update_arrival());
    }
    c.tick();
    assert_eq!(response()["state"]["dimension"], "overworld");
}

#[test]
fn spectator_agent_uses_its_own_portal_without_moving_the_host() {
    let mut c = Couch::travelling("away-spectator");
    c.cli("observe");
    c.send_to_nether(CLI);
    c.cli("gamemode spectator");
    let i = c.level_index(Dimension::Nether).unwrap();
    assert!(c.levels[i].world.set_block(CELL, Block::END_PORTAL));
    let portal = c.cli("place");
    assert_eq!(portal["state"]["dimension"], "nether");
    c.with_level(i, |g| g.guest_portals());
    assert_eq!(c.player_trips[0].to, Dimension::End);
    assert_eq!(c.dimension, Dimension::Overworld);
    assert_eq!(c.level_of(SEAT), Dimension::Overworld);
}

#[test]
fn only_the_local_credits_expire_on_their_own_timer() {
    use crate::app::credits::GuestCredits;
    let mut c = Couch::travelling("local-credits");
    c.cli("observe");
    for (name, credits) in [(SEAT, GuestCredits::Controller(0.0)), (CLI, GuestCredits::Network)] {
        c.depart_player(name, Dimension::Nether, TripRoute::At { pos: FEET });
        c.player_trips.last_mut().unwrap().credits = Some(credits);
    }
    c.update_credits(1.0);
    assert_eq!(c.player_trips[0].credits, Some(GuestCredits::Controller(1.0)));
    c.resolve_player_trips();
    assert_eq!(c.player_trips.len(), 2);
    c.update_credits(180.0);
    c.resolve_player_trips();
    assert_eq!(c.level_of(SEAT), Dimension::Nether);
    assert_eq!(c.player_trips.len(), 1);
    assert_eq!(c.player_trips[0].credits, Some(GuestCredits::Network));
    assert!(c.credits.is_none());
}

#[test]
fn seat_and_agent_can_travel_through_nether_and_end_portals_on_their_own() {
    let mut c = Couch::travelling("away-portals");
    let host = c.session.player.pos;
    c.cli("observe");
    let end = c.open_level(Dimension::End);
    let center = IVec2::new(end::SPAWN.x, end::SPAWN.z) / crate::world::chunk::CHUNK_SIZE_I;
    flat(&mut c.levels[end].world, center);
    let nether = c.level_index(Dimension::Nether).unwrap();
    let portal = IVec3::new(1, 64, 1);
    let feet = portal.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    // Each player's box enters an actual portal cell. Standing at the
    // other end during the cooldown must not bounce them straight back.
    for (who, stays) in [(SEAT, CLI), (CLI, SEAT)] {
        let b = c.agents.players.get_mut(who).unwrap();
        b.agent.set_mode(GameMode::Creative);
        b.agent.session.player.pos = feet;
        c.world.set_block(portal, Block::NETHER_PORTAL);
        c.levels[nether].world.set_block(portal, Block::NETHER_PORTAL);
        c.guest_portals();
        assert_eq!(c.player_trips.len(), 1);
        assert_eq!((&*c.player_trips[0].name, c.player_trips[0].to), (who, Dimension::Nether));
        c.resolve_player_trips();
        assert_eq!(c.level_of(who), Dimension::Nether);
        assert_eq!(c.level_of(stays), Dimension::Overworld);
        let step_out = |g: &mut Game| {
            g.agents.players.get_mut(who).unwrap().agent.session.player.pos = FEET;
            for _ in 0..10 {
                g.guest_portals();
            }
            g.agents.players.get_mut(who).unwrap().agent.session.player.pos = feet;
        };
        c.with_level(nether, |g| {
            g.agents.players.get_mut(who).unwrap().agent.session.player.pos = feet;
            g.guest_portals();
            assert!(g.player_trips.is_empty());
            step_out(g);
            g.guest_portals();
        });
        c.resolve_player_trips();
        assert_eq!(c.level_of(who), Dimension::Overworld);
        step_out(&mut c);
        assert!(c.world.set_block(portal, Block::END_PORTAL));
        c.guest_portals();
        c.resolve_player_trips();
        assert_eq!(c.level_of(who), Dimension::End);
        let exit = end::SPAWN + IVec3::new(0, 1, 0);
        c.with_level(end, |g| {
            assert!(g.world.set_block(exit, Block::END_PORTAL));
            g.agents.players.get_mut(who).unwrap().agent.session.player.pos =
                exit.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
            g.guest_portals();
        });
        if who == SEAT {
            assert!(c.player_trips[0].credits.is_some());
            c.skip_pad_credits(SEAT);
            c.resolve_player_trips();
            assert_eq!(c.player_trips.len(), 1, "a held button must not skip the roll");
            c.update_credits(1.0);
            c.skip_pad_credits(CLI);
            c.credits_done(SEAT);
            assert!(c.player_trips[0].credits.is_some(), "another player cannot dismiss the credits");
            c.skip_pad_credits(SEAT);
        }
        assert!(c.player_trips[0].credits.is_none(), "no LAN acknowledgement to wait for");
        c.resolve_player_trips();
        assert!(c.agents.players[who].seen_credits);
        assert_eq!(c.level_of(who), Dimension::Overworld);
        assert_eq!(c.level_of(stays), Dimension::Overworld);
        assert_eq!((c.dimension, c.session.player.pos), (Dimension::Overworld, host));
        assert!(c.credits.is_none());
    }
}

#[test]
fn a_pearl_brings_only_its_owner_and_only_when_alive_and_awake() {
    let mut c = Couch::travelling("away-pearls");
    let host = c.session.player.pos;
    c.cli("observe");
    let i = c.level_index(Dimension::Nether).unwrap();
    for who in [SEAT, CLI] {
        let bot = c.agents.players.get_mut(who).unwrap();
        let id = bot.id;
        bot.agent.set_mode(GameMode::Survival);
        let landing = FEET + DVec3::Z;
        c.with_level(i, |g| g.pearl_owner_away(id, landing));
        c.take_guest_pearl_trips();
        c.resolve_player_trips();
        assert_eq!(c.level_of(who), Dimension::Nether);
        let s = &c.levels[i].players[who].agent.session;
        assert_eq!((s.player.pos, s.vitals.health), (landing, 15.0));
        assert_eq!((c.dimension, c.session.player.pos), (Dimension::Overworld, host));
        let s = &mut c.levels[i].players.get_mut(who).unwrap().agent.session;
        if who == SEAT {
            s.vitals.health = 0.0;
            s.vitals.death = Some("test".into());
        } else {
            s.sleeping = Some(1.0);
        }
        c.pearl_owner_away(id, host);
        c.take_guest_pearl_trips();
        assert!(c.player_trips.is_empty());
        assert_eq!(c.level_of(who), Dimension::Nether);
    }
}

#[test]
fn a_seat_and_an_agent_rejoin_their_own_levels_and_keep_their_ids_across_restart() {
    let mut c = Couch::new("away-save");
    c.allow_commands = true;
    c.cli("observe");
    let (pad, cli) = (c.id, c.agents.players[CLI].id);
    let diamond = Some(Stack::new(Item::DIAMOND, 4));
    c.session().inventory.slots[0] = diamond;
    c.session().spawn_anchor = Some(CELL);
    let i = c.open_level(Dimension::Nether);
    c.levels[i].world.load_test_column(IVec2::ZERO, 63);
    let j = c.open_level(Dimension::End);
    c.levels[j].world.load_test_column(IVec2::ZERO, 63);
    // Two destinations from one batch leave the host in the Overworld.
    c.command_travel(vec![(pad, Dimension::Nether, FEET), (cli, Dimension::End, FEET + DVec3::X)]);
    c.resolve_player_trips();
    assert_eq!(c.dimension, Dimension::Overworld);
    assert_eq!(c.level_of(SEAT), Dimension::Nether);
    assert_eq!(c.level_of(CLI), Dimension::End);
    c.pads.seats[0].open(Menu::Pause { choice: 4 });
    assert!(c.press(Nav::A));
    assert!(!c.agents.players[SEAT].active);
    c.cli("leave");
    assert!(!c.agents.players[CLI].active);
    assert_eq!(c.join_pad(None).unwrap(), SEAT);
    c.weather.raining = true;
    c.day_time = 0.75;
    c.end_clock = 6_000;
    let end = c.cli("observe");
    assert_eq!(end["state"]["dimension"], "end");
    assert_eq!(end["raining"], false);
    assert_eq!(end["time"], 0.25);
    assert_eq!(c.level_of(SEAT), Dimension::Nether);
    c.save();
    assert_eq!(c.save_error, None);
    c.game = None;
    let mut game = start_test_server(&c.dir);
    game.server = None;
    game.lan.profile = "Host".into();
    c.game = Some(game);
    assert_eq!(c.online_bots().count(), 0);
    assert_eq!(c.join_pad(None).unwrap(), SEAT);
    assert_eq!(c.level_of(SEAT), Dimension::Nether);
    assert_eq!(c.cli("observe")["state"]["dimension"], "end");
    let s = &c.bot_anywhere(pad).unwrap().agent.session;
    assert_eq!((s.player.pos, s.spawn_anchor, s.inventory.slots[0]), (FEET, Some(CELL), diamond));
    assert_eq!(c.bot_anywhere(cli).unwrap().agent.session.player.pos, FEET + DVec3::X);
    assert!(c.find_agent(SEAT).is_err());
    c.find_agent("New").unwrap();
    let new = c.agents.players["New"].id;
    assert!(new != pad && new != cli);
    assert_eq!(c.online_bots().count(), 3);
}

#[test]
fn leaving_during_a_trip_preserves_the_destination_profile() {
    let mut c = Couch::travelling("away-leave");
    let id = c.id;
    c.press_pad_drop();
    c.pads.seats[0].held.walk = Vec2::Y;
    c.depart_player(SEAT, Dimension::Nether, TripRoute::At { pos: FEET });
    assert!(c.pads.seats[0].presses.is_empty());
    assert!(!c.pads.seats[0].held.any());
    c.leave_pad(SEAT);
    assert!(c.player_trips.is_empty());
    assert!(!c.agents.online(id));
    assert_eq!(c.join_pad(None).unwrap(), SEAT);
    assert_eq!(c.level_of(SEAT), Dimension::Nether);
    assert_eq!(c.bot_anywhere(id).unwrap().agent.session.player.pos, FEET);
}

#[test]
fn a_world_without_storage_still_takes_the_party_and_respects_command_destinations() {
    let mut c = Couch::travelling("away-fallback");
    // A legacy host has no region store and must drop the level it
    // leaves. Open the Nether with a working store, as the desktop
    // would. A failed background store must stop travel to avoid loss.
    c.settings_path = Some(c.dir.join("settings"));
    c.levels.clear();
    let i = c.open_level(Dimension::Nether);
    c.levels[i].world.load_test_column(IVec2::ZERO, 63);
    assert!(c.levels[i].world.writes_records());
    assert!(!c.keeps_levels());
    c.cli("observe");
    assert_eq!(cli_request(&mut c, "dimension nether")["ok"], false);
    let pad = c.id;
    let agent = c.agents.players[CLI].id;
    c.command_travel(vec![(pad, Dimension::Nether, FEET), (agent, Dimension::Nether, FEET + DVec3::X)]);
    assert_eq!(c.dimension, Dimension::Nether);
    assert!(c.levels.is_empty() && c.player_trips.is_empty());
    assert!(!c.update_arrival());
    assert_eq!(c.session.player.pos, FEET);
    assert_eq!(c.session().player.pos, FEET);
    assert_eq!(c.agents.players[CLI].agent.session.player.pos, FEET + DVec3::X);
    assert!(c.agents.players.values().all(|b| !b.follows_host));
}
