//! A windowless desktop game with a real controller seat and a followed
//! agent. Their positions can coincide without sharing a level.

use super::*;
use crate::app::{guest_travel::TripRoute, server::tests::open_test_server};
use crate::particles::{Particle, Request, Texture};
use glam::IVec2;
use voxelcraft::agent::Agent;
use voxelcraft::waypoints::player_uuid;

fn desktop(name: &str, run: impl FnOnce(&mut Game, &str)) {
    let (mut game, dir) = open_test_server(name);
    game.server = None;
    game.lan.profile = "Host".into();
    game.world.set_background(false);
    game.session.player.pos = DVec3::new(8.5, 65., 8.5);
    // Startup can have loaded the spawn column already. Installing it a
    // second time would invalidate the full-column check for return trips.
    let landing = game.session.player.pos.floor().as_ivec3();
    game.world.load_ground_now(landing, 0);
    assert!(game.ground_loaded(landing, 0));
    game.virtual_pad("play");
    let seat = game.split.follow[0].clone();
    run(&mut game, &seat);
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

fn add_agent(game: &mut Game, d: Dimension) {
    game.agents.insert("Scout".into(), Agent::new(game.session.player.pos + DVec3::X * 3.0));
    let bot = game.agents.players.get_mut("Scout").unwrap();
    bot.active = true;
    bot.dimension = Some(d);
    assert_eq!(game.place_returning_guest("Scout"), d);
    game.split_command("Scout").unwrap();
}

#[test]
fn a_trip_keeps_the_rectangle_and_only_one_stream_runs_per_viewed_level() {
    desktop("split-level-layout", |g, seat| {
        add_agent(g, Dimension::Nether);
        let index = g.level_index(Dimension::Nether).unwrap();
        let other = g.open_level(Dimension::End);
        let layout = g.viewports();
        let size = g.view_ui_size(seat).unwrap();
        assert_eq!(layout.len(), 3);
        assert!(g.split_command(seat).is_err(), "a controller needs its view");
        let pos = g.session.player.pos;
        g.depart_player(seat, Dimension::Nether, TripRoute::At { pos });
        assert!(matches!(g.place_of(seat), Some(Place::Trip(_))));
        assert_eq!(g.viewports(), layout);
        assert_eq!(g.view_ui_size(seat), Some(size));
        assert!(!g.views_settled(), "a loading panel isn't a finished screenshot");
        g.levels[index].world.load_test_column(IVec2::ZERO, 64);
        g.resolve_player_trips();
        assert!(matches!(g.place_of(seat), Some(Place::Level(i)) if i == index));
        let mut visited = Vec::new();
        g.for_viewed_levels(|g| {
            visited.push(g.dimension);
            assert_eq!(g.viewports(), layout);
            assert_eq!(g.followed().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), [seat, "Scout"]);
            assert_eq!(g.followed_here().count(), if g.host_here() { 0 } else { 2 });
        });
        assert_eq!(visited, [Dimension::Overworld, Dimension::Nether]);
        // As in the post-tick mesh sync, promote the destination
        // before another frame can stream around the new arrival.
        g.levels[index].set_viewed(true);
        assert!(g.levels[index].world.loaded_chunks() > 0);
        assert_eq!(g.levels[index].world.pending_jobs(), 0);
        assert!(!g.levels[index].world.view_streamed());
        let distance = g.world.render_distance();
        g.settings.render_distance = 6;
        g.stream_viewed_levels();
        assert_eq!(g.world.render_distance(), distance);
        assert!(g.levels[other].world.is_background());
        assert!(!g.levels[index].world.is_background());
        assert_eq!(g.levels[index].world.render_distance(), 3);
        assert_eq!(g.levels[index].world.simulation_distance(), g.settings.simulation_distance);
        assert!(g.levels[index].world.pending_jobs() > 0);
        g.split_command("Scout").unwrap();
        g.settings.render_distance = 2;
        g.stream_viewed_levels();
        assert_eq!(g.levels[index].world.render_distance(), 2);
        assert_eq!(g.viewports().len(), 2);
        g.with_level(index, |g| g.depart_player(seat, Dimension::Overworld, TripRoute::At { pos }));
        g.stream_viewed_levels();
        assert!(g.levels[index].world.is_background(), "the agent still plays but has no local eye");
        assert_eq!(g.viewports().len(), 2);
    });
}

#[test]
fn an_unfollowed_agent_animates_and_emits_events_only_in_its_own_level() {
    desktop("split-level-unseen", |g, _| {
        add_agent(g, Dimension::Nether);
        g.split_command("Scout").unwrap();
        let i = g.level_index(Dimension::Nether).unwrap();
        let bot = g.levels[i].players.get_mut("Scout").unwrap();
        let from = bot.agent.session.player.pos - DVec3::X;
        bot.agent.events.push(voxelcraft::agent::Event::ChorusTeleport(from));
        bot.agent.swings += 1;
        g.animate_players(0.05, 1., false);
        let bot = &g.levels[i].players["Scout"];
        assert!(bot.agent.events.is_empty());
        assert_eq!(bot.seen_swings, bot.agent.swings);
        assert!(g.world.particles.is_empty());
        assert!(g.levels[i].world.is_background());
        let effects = &mut g.levels[i].world.particles;
        assert!(effects.pop().is_some() && effects.pop().is_some() && effects.is_empty());
        g.split_command("Scout").unwrap();
        g.animate_players(0.05, 1., false);
        assert!(g.levels[i].world.particles.is_empty(), "no replay when the view opens");
    });
}

#[test]
fn a_seat_sees_its_own_weather_particles_and_hud() {
    desktop("split-level-presentation", |g, seat| {
        let now = Instant::now();
        let host = g.session.player.pos;
        g.weather.strength = 0.75;
        g.place_capture_pad(Dimension::Nether);
        let index = g.level_index(Dimension::Nether).unwrap();
        assert_eq!(g.levels[index].players[seat].agent.session.player.pos, host);
        let far = host + DVec3::X * 1024.;
        let bot = g.levels[index].players.get_mut(seat).unwrap();
        bot.agent.session.player.pos = far;
        bot.agent.previous_pos = far;
        let particle = |p| Request::Particle(Particle::new(p, Texture::Sprite(0)));
        g.levels[index].world.particles.extend([particle(host), particle(far)]);
        g.stream_viewed_levels();
        g.tick_levels(false);
        g.tick_views();
        g.with_level(index, |game| {
            let scene = game.view_scene(now, 0.5, 1.);
            assert_eq!(scene.rain, 0.);
            assert_eq!(scene.sky.daylight, Dimension::Nether.visual_sky_light_factor());
            assert!(game.particles.pool.iter().any(|p| p.pos == far));
            assert!(!game.particles.pool.iter().any(|p| p.pos == host));
            assert!(game.world.particles.is_empty());
            let bot = &game.agents.players[seat];
            assert!(!game.follower_ui(seat, bot, (640, 360), now).is_empty());
        });
        assert_eq!(g.view_scene(now, 0.5, 1.).rain, 0.75);
        assert!(!g.particles.pool.iter().any(|p| p.pos == far));
        g.with_level(index, |game| assert!(game.particles.pool.iter().any(|p| p.pos == far)));
        g.levels[index].players.get_mut(seat).unwrap().active = false;
        g.stream_viewed_levels();
        g.with_level(index, |game| assert!(game.particles.pool.iter().next().is_none()));
    });
}

#[test]
fn rain_wets_the_overworld_when_only_the_controller_can_see_it() {
    use crate::app::dimension::Arrival;
    desktop("split-level-weather", |g, _| {
        let pos = g.session.player.pos;
        assert!(g.switch_dimension(Dimension::Nether, Arrival::Command { pos }));
        g.place_capture_pad(Dimension::Overworld);
        g.weather.strength = 0.75;
        g.update_weathering(true);
        g.stream_viewed_levels();
        g.tick_levels(true);
        assert_eq!(g.weathering.wet, 0.0);
        let i = g.level_index(Dimension::Overworld).unwrap();
        g.with_level(i, |game| {
            assert_eq!(game.weathering.wet, 0.75);
            assert_eq!(game.view_scene(Instant::now(), 1., 1.).rain, 0.75);
        });
        assert_eq!(g.weathering.wet, 0.0);
    });
}

#[test]
fn framed_and_dropped_compasses_use_their_own_bearing_in_each_view() {
    use crate::entity::draw_distance::DrawDistance;
    use crate::inventory::Stack;
    use crate::item::Item;
    use crate::world::block::Block;
    use glam::IVec3;

    desktop("split-level-items", |g, seat| {
        let pos = DVec3::new(108.5, 65., 8.5);
        let stack = Stack::new(Item::RECOVERY_COMPASS, 1);
        let check = |g: &mut Game| {
            let host = g.session.player.pos;
            g.session.player.yaw = 0.;
            g.session.last_death = Some((glam::IVec3::new(8, 65, 32), g.dimension));
            let player = &mut g.agents.players.get_mut(seat).unwrap().agent.session;
            player.player.pos = pos;
            player.player.yaw = 0.;
            player.last_death = Some((glam::IVec3::new(128, 65, 8), g.dimension));
            g.mobs.entities.pop_item_at(stack, pos);
            g.mobs.entities.pop_item_at(Stack::new(Item::BREAD, 1), host);
            let mut first = g.dial_of(&g.session.player);
            let mut second = g.dial_of(&g.agents.players[seat].agent.player);
            // The players have different deaths. A non-player gets the
            // lost needle in both views, regardless of who is closer.
            first.spin = 0.25;
            second.spin = first.spin;
            let expected = stack.item.dial_layer(crate::item::Dial { death: None, ..second });
            assert_ne!(expected, stack.item.dial_layer(first));
            assert_ne!(expected, stack.item.dial_layer(second));
            let visible = g.item_models(1., pos, second, None);
            assert_eq!(visible.len(), 1);
            assert_eq!(visible[0].icon, expected);
            assert!(g.item_models(1., pos, second, Some(crate::entity::targets::Key::Item(0))).is_empty());
            let here = g.item_models(1., host, first, None);
            assert_eq!(here.len(), 1);
            assert_eq!(here[0].icon, crate::item::stack_flat_layer(&Stack::new(Item::BREAD, 1)));

            let wall = IVec3::new(110, 65, 8);
            if g.world.get_block(wall).is_none() {
                g.world.load_test_column(IVec2::new(3, 0), 63);
            }
            g.world.set_block(wall, Block::STONE);
            g.place_scripted_decor(wall, IVec3::NEG_X, Item::ITEM_FRAME, Some(stack.item));
            let draw = DrawDistance::fog_only(64.);
            let frame = |g: &Game, dial| g.decor_models(pos, dial, &draw, None).next().unwrap().icon;
            assert_eq!(frame(g, first), expected);
            assert_eq!(frame(g, second), expected);
            g.mobs.entities.decor.last_mut().unwrap().item = Some(Stack::new(Item::COMPASS, 1));
            // Facing west, the frame's zero turn looks east. The spawn
            // is east of the frame and the player is looking elsewhere.
            second.spawn_dimension = g.dimension;
            second.spawn_x = 122.5;
            second.spawn_z = 8.5;
            second.yaw = std::f32::consts::PI;
            let east = second.at(0., 109.96875, 8.5);
            assert_eq!(frame(g, second), Item::COMPASS.dial_layer(east));
            g.mobs.entities.decor.last_mut().unwrap().rotation = 2;
            assert_eq!(
                frame(g, second),
                Item::COMPASS.dial_layer(east.at(std::f32::consts::FRAC_PI_2, east.x, east.z))
            );
        };
        check(g);
        g.place_capture_pad(Dimension::End);
        let end = g.level_index(Dimension::End).unwrap();
        g.with_level(end, check);
    });
}

#[test]
fn the_host_joins_an_already_viewed_level_without_restarting_its_presentation() {
    use crate::app::dimension::Arrival;
    desktop("split-level-promote", |g, seat| {
        g.place_capture_pad(Dimension::End);
        add_agent(g, Dimension::End);
        let i = g.level_index(Dimension::End).unwrap();
        g.levels[i].world.load_test_column(IVec2::ZERO, 64);
        g.stream_viewed_levels();
        assert!(g.levels[i].world.take_mesh_reset(), "first upload to a new store");
        let pos = g.session.player.pos;
        let marker = |n| Particle::new(pos, Texture::Sprite(n));
        g.particles.pool.spawn(marker(1));
        g.with_level(i, |g| g.particles.pool.spawn(marker(2)));
        let mut flash = voxelcraft::atmosphere::EndFlash::default();
        g.end_clock = (600..1200)
            .find(|&clock| {
                flash.tick(clock);
                flash.intensity(1.) > 0.5
            })
            .unwrap();
        g.tick_views();
        assert_eq!(g.end_flash.intensity(g.dimension, 1.), 0., "the host is still in the Overworld");
        g.with_level(i, |g| {
            let view = &g.agents.players[seat].view;
            assert!(g.lightmap_inputs(view, 1.).end_flash.is_some());
            assert_eq!(g.end_flash.delay, 29, "one tick of the level even with two eyes");
        });
        assert!(g.switch_dimension(Dimension::End, Arrival::Command { pos }));
        assert_eq!(g.followed_here().count(), 2);
        assert_eq!(g.world.render_distance(), g.settings.render_distance);
        assert!(!g.world.take_mesh_reset(), "keeps meshes in the new host's level");
        assert!(g.levels[g.level_index(Dimension::Overworld).unwrap()].world.is_background());
        assert_eq!(g.particles.pool.iter().map(|p| p.texture).collect::<Vec<_>>(), [Texture::Sprite(2)]);
        assert_eq!(g.end_flash.intensity(g.dimension, 1.), flash.intensity(1.));
        assert_eq!(g.end_flash.delay, 29);
    });
}

#[test]
fn the_host_leaves_other_views_and_locators_while_reading_the_credits() {
    use crate::app::{dimension::Arrival, lan::PlayerRef};
    desktop("split-level-credits", |g, seat| {
        let pos = g.session.player.pos;
        g.place_capture_pad(Dimension::End);
        let i = g.level_index(Dimension::End).unwrap();
        g.levels[i].world.load_test_column(IVec2::ZERO, 64);
        assert!(g.switch_dimension(Dimension::End, Arrival::Command { pos }));
        let check = |g: &mut Game, present: bool| {
            assert!(g.host_here());
            g.tick_waypoints();
            let avatars = g.other_avatars(Some(seat), &g.session, &g.agents, Default::default(), 1.);
            assert_eq!(avatars.len(), usize::from(present));
            if let Some(avatar) = avatars.first() {
                assert!(std::ptr::eq(avatar.0, &g.session.player));
            }
            let ropes = g.ropers(&PlayerRef::Agent(seat.to_owned()), true, 1.);
            assert_eq!(ropes.len(), 1 + usize::from(present));
            assert_eq!(g.locator.seats[seat].get(player_uuid("Host")).is_some(), present);
        };
        check(g, true);
        g.credits = Some(0.);
        check(g, false);
        g.credits = None;
        check(g, true);
    });
}

#[test]
fn each_locator_bar_projects_from_its_rendered_camera() {
    use crate::app::screen_effects::Eye;
    use glam::{IVec3, Vec3};
    use voxelcraft::camera::CameraMode;
    use voxelcraft::entity::{MobKind, mounts::MOB_VEHICLE};
    use voxelcraft::waypoints::{self, Kind, Op, Packet};
    use voxelcraft::world::block::Block;

    desktop("split-locator-eye", |g, seat| {
        g.session.player.pos = DVec3::new(16.5, 200.0, 8.5);
        g.session.player.yaw = 0.0;
        g.session.player.pitch = 0.0;
        g.camera = CameraMode::Third;
        let id = player_uuid("Scout");
        g.locator.here.apply(&Packet {
            op: Op::Track,
            id,
            icon: Default::default(),
            kind: Kind::Position(IVec3::new(16, 201, 18)),
        });
        let dot = |g: &Game| {
            let bar = g.host_bar_view();
            waypoints::layout(320, 240, bar.waypoints, &Default::default(), &bar.camera, bar.own, bar.feet, &|_| None)
                .into_iter()
                .find(|d| d.id == id)
                .map(|d| d.x)
        };
        // The dot is inside Java's 60-degree limit at eight blocks, but
        // outside it at four or when a wall clips the mount's camera.
        assert_eq!(g.host_bar_view().camera.pos.x, 12.5);
        assert_eq!(dot(g), None);
        g.mobs.entities.spawn(MobKind::HappyGhast, g.session.player.pos);
        g.mobs.entities.ensure_mob_ids();
        g.session.player.vehicle = Some(MOB_VEHICLE | g.mobs.entities.mobs.last().unwrap().uid);
        assert_eq!(g.host_bar_view().camera.pos.x, 8.5, "the mount's camera distance");
        assert!(dot(g).is_some());
        let wall = IVec3::new(12, 201, 8);
        assert!(g.world.set_block(wall, Block::STONE));
        assert_eq!(dot(g), None);
        assert!(g.world.set_block(wall, Block::AIR));

        // The mounted camera partway through a step.
        let eye = Eye {
            camera: g.session.player.eye() - DVec3::X * 8.25,
            forward: Vec3::X,
            fov: 87.0,
            hud_fov: 70.0,
            time: 1.0,
            alpha: 0.5,
        };
        g.view.eye.set(Some(eye));
        let bar = g.host_bar_view();
        assert!(dot(g).is_some());
        assert_eq!((bar.camera.pos, bar.camera.fov), (eye.camera, eye.fov));
        assert_eq!(bar.feet, g.session.player.pos, "style distance still uses the entity");

        // Looking due south, a point straight ahead stays centred.
        g.session.player.yaw = std::f32::consts::FRAC_PI_2;
        g.view.eye.set(Some(Eye { camera: g.session.player.eye(), forward: g.session.player.forward(), ..eye }));
        assert_eq!(dot(g), Some(160 - waypoints::DOT / 2));

        // Front view reverses the seat's look. Its HUD needs the clipped
        // camera, the rendered pitch and its own field of view.
        let bot = g.agents.players.get_mut(seat).unwrap();
        bot.camera = CameraMode::Front;
        let front = Eye {
            camera: bot.agent.player.eye() + DVec3::new(2.3, -1.1, 0.0),
            forward: Vec3::new(-3f32.sqrt() / 2.0, 0.5, 0.0),
            fov: 65.0,
            ..eye
        };
        bot.view.eye.set(Some(front));
        g.locator.seats.entry(seat.to_owned()).or_default();
        let camera = g.seat_bar_view(seat, &g.agents.players[seat]).unwrap().camera;
        assert_eq!((camera.pos, camera.fov), (front.camera, front.fov));
        assert!((camera.yaw - 90.0).abs() < 1e-4 && (camera.pitch + 30.0).abs() < 1e-4, "{camera:?}");
    });
}

#[test]
fn locator_connections_are_local_even_when_two_players_travel_together() {
    desktop("split-level-waypoints", |g, seat| {
        add_agent(g, Dimension::Overworld);
        g.tick_waypoints();
        assert!(g.locator.here.get(player_uuid(seat)).is_some());
        assert!(g.locator.seats[seat].get(player_uuid("Host")).is_some());
        // A new local screen can join an existing receiver. Neither the
        // receiver nor the transmitters have moved in the meantime.
        g.locator.seats.remove(seat);
        g.tick_waypoints();
        assert!(g.locator.seats[seat].get(player_uuid("Host")).is_some());
        g.place_capture_pad(Dimension::Nether);
        g.tick_waypoints();
        assert!(g.locator.here.get(player_uuid(seat)).is_none());
        assert!(!g.locator.seats[seat].has_waypoints());
        g.agents.players.get_mut("Scout").unwrap().dimension = Some(Dimension::Nether);
        g.place_returning_guest("Scout");
        g.tick_waypoints();
        assert!(!g.locator.here.has_waypoints());
        assert!(g.locator.seats[seat].get(player_uuid("Scout")).is_some());
        let index = g.level_index(Dimension::Nether).unwrap();
        g.with_level(index, |game| {
            for name in [seat, "Scout"] {
                let pos = game.agents.players[name].agent.session.player.pos;
                game.depart_player(name, Dimension::Overworld, TripRoute::At { pos });
            }
        });
        g.resolve_player_trips();
        assert!(g.player_trips.is_empty(), "both travellers must have arrived before the locator tick");
        assert_eq!(g.followed_here().count(), 2);
        g.tick_waypoints();
        assert!(g.locator.seats[seat].get(player_uuid("Scout")).is_some());
        assert!(g.locator.seats[seat].get(player_uuid("Host")).is_some());
    });
}

#[test]
fn the_end_flash_follows_the_remaining_view_during_host_credits() {
    use crate::app::dimension::Arrival;
    use crate::audio::{Sound, named_tests::Ear};
    use voxelcraft::event_cues::Cue;

    desktop("split-level-credits-flash", |g, seat| {
        let pos = g.session.player.pos;
        g.place_capture_pad(Dimension::End);
        assert!(g.switch_dimension(Dimension::End, Arrival::Command { pos }));
        g.agents.players.get_mut(seat).unwrap().agent.session.player.pos = pos + DVec3::Z * 100.;
        assert!(g.begin_credits());
        let ear = Ear::new(&mut g.audio, None);
        let mut flash = voxelcraft::atmosphere::EndFlash::default();
        g.end_clock = (600..1200)
            .find(|&t| {
                flash.tick(t);
                flash.started()
            })
            .unwrap();
        for _ in 0..29 {
            g.tick_lightmap_clock();
            g.tick_views();
        }
        assert!(ear.heard().is_empty());
        let player = &mut g.agents.players.get_mut(seat).unwrap().agent.session.player;
        player.pos.x += 3.;
        let at = player.eye() + DVec3::from_array(flash.sound_direction().map(f64::from)) * 10.;
        g.tick_lightmap_clock();
        g.tick_views();
        let plays = ear.heard();
        assert_eq!(plays.len(), 1);
        assert_eq!(plays[0].sound, Some(Sound::Event(Cue::WeatherEndFlash)));
        assert_eq!(plays[0].pos, Some(at.as_vec3().to_array()));

        // The last viewer leaves with a sound pending. An absent host
        // must neither hear it nor start one for the next flash.
        g.end_clock = 1200;
        while g.end_flash.delay == 0 && g.end_clock < 1800 {
            g.tick_lightmap_clock();
            g.end_clock += 1;
        }
        assert_eq!(g.end_flash.delay, 29);
        g.agents.players.get_mut(seat).unwrap().active = false;
        g.sync_listeners();
        for t in g.end_clock..2400 {
            g.end_clock = t;
            g.tick_lightmap_clock();
        }
        assert!(ear.heard().is_empty());
    });
}
