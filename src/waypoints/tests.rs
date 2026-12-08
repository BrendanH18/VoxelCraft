use glam::{DVec3, IVec3};
use serde_json::json;

use super::*;

const A: PlayerId = PlayerId(0);
const B: PlayerId = PlayerId(1);

fn receiver(id: PlayerId, pos: DVec3) -> Receiver {
    Receiver { id, pos, spectator: false, range: 6.0e7, view_distance: 12 }
}

fn transmitter(n: u128, player: Option<PlayerId>, pos: DVec3) -> Transmitter {
    Transmitter {
        uuid: Uuid(n),
        player,
        pos,
        spectator: false,
        range: 6.0e7,
        icon: Icon::default(),
        riders: Vec::new(),
    }
}

fn none(_: Uuid) -> Option<(IVec3, DVec3)> {
    None
}

#[test]
fn players_track_each_other_but_not_themselves() {
    let mut s = ServerWaypoints::default();
    let rs = [receiver(A, DVec3::ZERO), receiver(B, DVec3::new(5.5, 64.0, 3.5))];
    let ts = [transmitter(10, Some(A), DVec3::ZERO), transmitter(11, Some(B), DVec3::new(5.5, 64.0, 3.5))];
    let out = s.update(true, &rs, &ts);
    assert_eq!(out.len(), 2);
    assert!(out.iter().all(|(_, p)| p.op == Op::Track));
    assert_eq!(s.tracked(A), [(Uuid(11), Kind::Position(IVec3::new(5, 64, 3)))]);
    assert_eq!(s.tracked(B), [(Uuid(10), Kind::Position(IVec3::new(0, 0, 0)))]);
    // Nothing moved: nothing is sent.
    assert!(s.update(true, &rs, &ts).is_empty());
}

#[test]
fn the_server_chooses_position_chunk_or_azimuth_by_distance() {
    let kind = |x: f64, view: i32| {
        let mut s = ServerWaypoints::default();
        let r = Receiver { view_distance: view, ..receiver(A, DVec3::new(0.5, 64.0, 0.5)) };
        s.update(true, &[r], &[transmitter(7, None, DVec3::new(x, 64.0, 0.5))]);
        s.tracked(A).first().map(|t| t.1)
    };
    // In a visible chunk: the block.
    assert_eq!(kind(100.5, 12), Some(Kind::Position(IVec3::new(100, 64, 0))));
    // `isWithinDistance`: chunk 6 is five chunks past the neighbour ring,
    // inside a view distance of 6 but not of 5.
    assert_eq!(kind(100.5, 6), Some(Kind::Position(IVec3::new(100, 64, 0))));
    assert_eq!(kind(100.5, 5), Some(Kind::Chunk(6, 0)));
    // Past 332 blocks and out of view: the direction.
    let Some(Kind::Azimuth(a)) = kind(400.5, 12) else { panic!("an azimuth") };
    // The yaw that faces the source from the receiver: east, -90°.
    assert!((a.to_degrees() + 90.0).abs() < 1e-4, "{}", a.to_degrees());
    // Past 332 blocks with its chunk in view: still an azimuth, since
    // `makeWaypointConnectionWith` asks about the distance first.
    assert!(matches!(kind(400.5, 32), Some(Kind::Azimuth(_))));
}

#[test]
fn ranges_hide_waypoints_as_javas_do() {
    let r = receiver(A, DVec3::ZERO);
    let mut t = transmitter(1, None, DVec3::new(10.0, 0.0, 0.0));
    assert!(!ignores(&t, &r));
    // `distanceTo >= min(transmit, receive)`.
    t.range = 10.0;
    assert!(ignores(&t, &r));
    t.range = 10.001;
    assert!(!ignores(&t, &r));
    let short = Receiver { range: 9.0, ..r.clone() };
    assert!(ignores(&t, &short));
    // A spectator receiver sees everything; a spectator source is hidden.
    let watcher = Receiver { spectator: true, range: 1.0, ..r.clone() };
    assert!(!ignores(&Transmitter { range: 1.0, ..t.clone() }, &watcher));
    assert!(ignores(&Transmitter { spectator: true, ..t.clone() }, &r));
    // A waypoint is hidden from its own passengers.
    assert!(ignores(&Transmitter { riders: vec![A], ..t.clone() }, &r));

    let mut s = ServerWaypoints::default();
    let near = transmitter(1, None, DVec3::new(10.0, 0.0, 0.0));
    s.update(true, std::slice::from_ref(&r), std::slice::from_ref(&near));
    assert_eq!(s.tracked(A).len(), 1);
    // A transmit range of zero (sneaking, a carved pumpkin, invisibility)
    // untracks the waypoint.
    let hidden = Transmitter { range: 0.0, ..near.clone() };
    let out = s.update(true, std::slice::from_ref(&r), std::slice::from_ref(&hidden));
    assert_eq!(out, [(A, Packet { op: Op::Untrack, id: Uuid(1), icon: Icon::default(), kind: Kind::Empty })]);
    // And it comes back.
    let out = s.update(true, std::slice::from_ref(&r), std::slice::from_ref(&near));
    assert_eq!(out[0].1.op, Op::Track);
    // A receiver whose receive range falls to zero loses everything.
    let deaf = Receiver { range: 0.0, ..r.clone() };
    let out = s.update(true, &[deaf], std::slice::from_ref(&near));
    assert_eq!(out.len(), 1);
    assert_eq!(out[0].1.op, Op::Untrack);
}

#[test]
fn the_locator_bar_rule_breaks_and_remakes_every_connection() {
    let mut s = ServerWaypoints::default();
    let rs = [receiver(A, DVec3::ZERO)];
    let ts = [transmitter(1, None, DVec3::new(3.0, 0.0, 0.0)), transmitter(2, None, DVec3::new(-3.0, 0.0, 0.0))];
    assert_eq!(s.update(true, &rs, &ts).len(), 2);
    let off = s.update(false, &rs, &ts);
    assert_eq!(off.len(), 2);
    assert!(off.iter().all(|(_, p)| p.op == Op::Untrack));
    assert!(s.update(false, &rs, &ts).is_empty());
    assert_eq!(s.update(true, &rs, &ts).len(), 2);
}

#[test]
fn connections_update_and_break_as_javas_do() {
    let mut s = ServerWaypoints::default();
    let rs = [receiver(A, DVec3::new(0.5, 64.0, 0.5))];
    let at = |x: f64| [transmitter(1, None, DVec3::new(x, 64.0, 0.5))];
    s.update(true, &rs, &at(10.5));
    // One block: an update of the same connection.
    let out = s.update(true, &rs, &at(11.5));
    assert_eq!(
        out,
        [(
            A,
            Packet { op: Op::Update, id: Uuid(1), icon: Icon::default(), kind: Kind::Position(IVec3::new(11, 64, 0)) }
        )]
    );
    // Two blocks at once (Manhattan > 1): the connection is made again.
    let out = s.update(true, &rs, &at(13.5));
    assert_eq!(out[0].1.op, Op::Track);
    assert_eq!(out[0].1.kind, Kind::Position(IVec3::new(13, 64, 0)));
    // A new icon (`/waypoint modify`) remakes it with the icon.
    let mut ts = at(13.5);
    ts[0].icon.color = Some(0xFF0000);
    let out = s.update(true, &rs, &ts);
    assert_eq!(out[0].1.op, Op::Track);
    assert_eq!(out[0].1.icon.color, Some(0xFF0000));

    // An azimuth is sent again only past half a degree.
    let mut s = ServerWaypoints::default();
    let r = Receiver { view_distance: 2, ..rs[0].clone() };
    let around = |deg: f64| {
        let a = deg.to_radians();
        [transmitter(1, None, DVec3::new(0.5 + 1000.0 * a.sin(), 64.0, 0.5 + 1000.0 * a.cos()))]
    };
    s.update(true, std::slice::from_ref(&r), &around(0.0));
    assert!(s.update(true, std::slice::from_ref(&r), &around(0.4)).is_empty());
    let out = s.update(true, std::slice::from_ref(&r), &around(0.6));
    assert_eq!(out[0].1.op, Op::Update);
}

#[test]
fn clients_apply_track_update_and_untrack() {
    let mut c = ClientWaypoints::default();
    let icon = Icon { style: BOWTIE_STYLE.into(), color: Some(0x123456) };
    c.apply(&Packet { op: Op::Track, id: Uuid(5), icon: icon.clone(), kind: Kind::Chunk(1, 2) });
    assert!(c.has_waypoints());
    // An update of another type is refused, as `TrackedWaypoint.update` does.
    c.apply(&Packet { op: Op::Update, id: Uuid(5), icon: Icon::default(), kind: Kind::Azimuth(1.0) });
    assert_eq!(c.get(Uuid(5)).map(|t| t.kind), Some(Kind::Chunk(1, 2)));
    c.apply(&Packet { op: Op::Update, id: Uuid(5), icon: Icon::default(), kind: Kind::Chunk(3, 4) });
    assert_eq!(c.get(Uuid(5)), Some(&Tracked { icon, kind: Kind::Chunk(3, 4) }));
    c.apply(&Packet { op: Op::Untrack, id: Uuid(5), icon: Icon::default(), kind: Kind::Empty });
    assert!(!c.has_waypoints());
}

#[test]
fn packets_round_trip() {
    for kind in [Kind::Empty, Kind::Position(IVec3::new(-5, 70, 123_456)), Kind::Chunk(-3, 9), Kind::Azimuth(-2.5)] {
        for icon in [Icon::default(), Icon { style: "pack:star".into(), color: Some(0xABCDEF) }] {
            let p = Packet { op: Op::Update, id: Uuid(0x0123_4567_89ab_cdef_0011_2233_4455_6677), icon, kind };
            let mut bytes = Vec::new();
            p.encode(&mut bytes);
            assert_eq!(Packet::decode(&bytes), Some(p));
            assert_eq!(Packet::decode(&bytes[..bytes.len() - 1]), None);
        }
    }
}

#[test]
fn icons_save_as_javas_and_take_team_colours() {
    assert!(!Icon::default().has_data());
    let icon = Icon { style: BOWTIE_STYLE.into(), color: Some(0x00FF00) };
    assert!(icon.has_data());
    assert_eq!(icon.to_json(), json!({"style": "minecraft:bowtie", "color": 65280}));
    assert_eq!(Icon::from_json(&icon.to_json()), Some(icon.clone()));
    assert_eq!(
        Icon::from_json(&json!({"style": "bowtie", "color": [1.0, 0.0, 0.5]})),
        Some(Icon { style: BOWTIE_STYLE.into(), color: Some(0xFF007F) })
    );
    assert_eq!(Icon::from_json(&json!({"color": 1})), None);
    // `cloneAndAssignStyle`: the command's colour, else the team's; a black
    // team shows dark grey.
    assert_eq!(Icon::default().assigned(Some(TeamColor::Red)).color, Some(TeamColor::Red.rgb()));
    assert_eq!(Icon::default().assigned(Some(TeamColor::Black)).color, Some(0x303030));
    assert_eq!(icon.assigned(Some(TeamColor::Red)).color, Some(0x00FF00));
    assert_eq!(Icon::default().assigned(None).color, None);
}

#[test]
fn colours_follow_javas_arithmetic() {
    // `UUID.hashCode` of Notch's offline UUID.
    let notch = player_uuid("Notch");
    assert_eq!(notch.to_string(), "b50ad385-829d-3141-a216-7e7d7539ba7f");
    assert_eq!(uuid_hash(notch), -524_802_362);
    // `ARGB.setBrightness`.
    assert_eq!(set_brightness(0xFF0000, 0.9), 0xE60000);
    assert_eq!(set_brightness(0x808080, 0.9), 0xE6E6E6);
    assert_eq!(set_brightness(0x000000, 0.9), 0xE6E6E6);
    assert_eq!(set_brightness(0x336699, 1.0), 0x55AAFF);
    assert_eq!(set_brightness(0x00FF80, 0.5), 0x008040);
    assert_eq!(default_color(notch), set_brightness(0xB826C6, 0.9));
}

#[test]
fn styles_pick_sprites_by_distance() {
    let styles = Styles::default();
    let d = styles.get(DEFAULT_STYLE).expect("default");
    let pick = |s: &Style, distance: f32| s.sprite(distance).to_string();
    assert_eq!(pick(d, 0.0), "minecraft:default_0");
    assert_eq!(pick(d, 127.9), "minecraft:default_0");
    assert_eq!(pick(d, 128.0), "minecraft:default_1");
    assert_eq!(pick(d, 229.0), "minecraft:default_1");
    assert_eq!(pick(d, 230.0), "minecraft:default_2");
    assert_eq!(pick(d, 331.9), "minecraft:default_2");
    assert_eq!(pick(d, 332.0), "minecraft:default_3");
    assert_eq!(pick(d, f32::INFINITY), "minecraft:default_3");
    let b = styles.get(BOWTIE_STYLE).expect("bowtie");
    assert_eq!(pick(b, 63.0), "minecraft:bowtie");
    assert_eq!(pick(b, 64.0), "minecraft:default_0");
    assert_eq!(pick(b, 200.0), "minecraft:default_1");
    assert_eq!(pick(b, 300.0), "minecraft:default_2");
    assert_eq!(pick(b, 400.0), "minecraft:default_3");
    // Three sprites: the middle one between the distances.
    let three = Style::parse(&json!({"near_distance": 10, "far_distance": 20, "sprites": ["a", "b", "c"]})).unwrap();
    assert_eq!(three.sprite(19.0), "minecraft:b");
    // `validate`.
    assert!(Style::parse(&json!({"sprites": []})).is_err());
    assert!(Style::parse(&json!({"near_distance": 0, "sprites": ["a"]})).is_err());
    assert!(Style::parse(&json!({"near_distance": 400, "sprites": ["a"]})).is_err());
    assert!(Style::parse(&json!({"far_distance": 60_000_001, "sprites": ["a"]})).is_err());
    assert!(Style::parse(&json!({"near_distance": 5, "sprites": ["a"]})).is_ok());
}

fn camera(pos: DVec3, yaw: f32, pitch: f32) -> Camera {
    Camera { pos, yaw, pitch, fov: 70.0 }
}

#[test]
fn the_bar_places_dots_as_javas_does() {
    assert_eq!(bar_origin(427, 240), (122, 211));
    let mut c = ClientWaypoints::default();
    let icon = Icon { style: DEFAULT_STYLE.into(), color: Some(0xFF0000) };
    let eye = DVec3::new(0.5, 65.62, 0.5);
    let ahead = |deg: f64, d: f64| {
        let a = deg.to_radians();
        IVec3::new((0.5 - d * a.sin()).floor() as i32, 65, (0.5 + d * a.cos()).floor() as i32)
    };
    // Java's yaw: 0 faces south (+Z), -90 east, so 30° to the left.
    c.apply(&Packet { op: Op::Track, id: Uuid(1), icon: icon.clone(), kind: Kind::Position(IVec3::new(0, 65, 50)) });
    c.apply(&Packet { op: Op::Track, id: Uuid(2), icon: icon.clone(), kind: Kind::Position(ahead(-30.0, 200.0)) });
    c.apply(&Packet { op: Op::Track, id: Uuid(3), icon: icon.clone(), kind: Kind::Position(ahead(90.0, 20.0)) });
    c.apply(&Packet { op: Op::Track, id: Uuid(4), icon: Icon::default(), kind: Kind::Azimuth(0.0) });
    let cam = camera(eye, 0.0, 0.0);
    let styles = Styles::default();
    let dots = layout(427, 240, &c, &styles, &cam, Uuid(99), DVec3::new(0.5, 64.0, 0.5), &none);
    // Farthest first; the one 90° to the side is off the bar.
    let ids: Vec<u128> = dots.iter().map(|d| d.id.0).collect();
    assert_eq!(ids, [4, 2, 1]);
    // `screenMiddle` = ceil((427 - 9) / 2) = 209, `top - 2` = 209.
    let one = &dots[2];
    assert_eq!((one.x, one.y), (209, 209));
    assert_eq!(one.sprite.as_deref(), Some("minecraft:default_0"));
    assert_eq!(one.color, 0xFF0000);
    assert_eq!(one.arrow, None);
    // 30° left: floor(-30 * 173 / 120) = -44 (a hair under 30 here: -43).
    let two = &dots[1];
    assert!(two.x == 209 - 44 || two.x == 209 - 43, "{}", two.x);
    assert_eq!(two.sprite.as_deref(), Some("minecraft:default_1"));
    // The azimuth: straight ahead, the farthest sprite, the UUID's colour.
    let four = &dots[0];
    assert_eq!(four.x, 209);
    assert_eq!(four.sprite.as_deref(), Some("minecraft:default_3"));
    assert_eq!(four.color, default_color(Uuid(4)));
    // The viewer's own waypoint is never drawn.
    let mine = layout(427, 240, &c, &styles, &cam, Uuid(1), DVec3::new(0.5, 64.0, 0.5), &none);
    assert!(mine.iter().all(|d| d.id != Uuid(1)));
    // A style no pack has: the missing sprite.
    c.apply(&Packet {
        op: Op::Track,
        id: Uuid(5),
        icon: Icon { style: "pack:gone".into(), color: None },
        kind: Kind::Azimuth(0.1),
    });
    let dots = layout(427, 240, &c, &styles, &cam, Uuid(99), DVec3::ZERO, &none);
    assert_eq!(dots.iter().find(|d| d.id == Uuid(5)).map(|d| d.sprite.clone()), Some(None));
}

#[test]
fn the_visible_range_is_javas_half_open_sixty_degrees() {
    let edge = |deg: f32| {
        let mut c = ClientWaypoints::default();
        // An azimuth's yaw is exact.
        c.apply(&Packet { op: Op::Track, id: Uuid(1), icon: Icon::default(), kind: Kind::Azimuth(deg.to_radians()) });
        layout(200, 100, &c, &Styles::default(), &camera(DVec3::ZERO, 0.0, 0.0), Uuid(9), DVec3::ZERO, &none)
            .first()
            .map(|d| d.x)
    };
    let middle = 96; // ceil((200 - 9) / 2)
    assert_eq!(edge(0.0), Some(middle));
    assert_eq!(edge(59.9), Some(middle + (59.9_f64 * 173.0 / 120.0).floor() as i32));
    assert_eq!(edge(-59.9), Some(middle + (-59.9_f64 * 173.0 / 120.0).floor() as i32));
    assert_eq!(edge(-60.5), None);
    assert_eq!(edge(61.0), None);
}

#[test]
fn yaw_and_pitch_follow_the_camera() {
    let id = Uuid(1);
    let at = |v: IVec3| Tracked { icon: Icon::default(), kind: Kind::Position(v) };
    let cam = camera(DVec3::new(0.5, 64.5, 0.5), 0.0, 0.0);
    // East (+X) is to the left of a camera facing south.
    assert!((at(IVec3::new(10, 64, 0)).yaw_angle(id, &cam, &none) + 90.0).abs() < 1e-3);
    assert!((at(IVec3::new(-10, 64, 0)).yaw_angle(id, &cam, &none) - 90.0).abs() < 1e-3);
    assert!(at(IVec3::new(0, 64, 10)).yaw_angle(id, &cam, &none).abs() < 1e-3);
    // A point far above shows the up arrow, far below the down arrow.
    assert_eq!(at(IVec3::new(0, 90, 10)).pitch(id, &cam, &none), Pitch::Up);
    assert_eq!(at(IVec3::new(0, 40, 10)).pitch(id, &cam, &none), Pitch::Down);
    assert_eq!(at(IVec3::new(0, 64, 10)).pitch(id, &cam, &none), Pitch::None);
    // Behind the camera, `transformProject`'s divide by a negative w flips
    // the projected y: far above or below still points the right way, but
    // within the view's height Java's `isBehindCamera` branch reads the
    // flipped sign, so a point just above shows the down arrow.
    assert_eq!(at(IVec3::new(0, 80, -10)).pitch(id, &cam, &none), Pitch::Up);
    assert_eq!(at(IVec3::new(0, 48, -10)).pitch(id, &cam, &none), Pitch::Down);
    assert_eq!(at(IVec3::new(0, 70, -10)).pitch(id, &cam, &none), Pitch::Down);
    assert_eq!(at(IVec3::new(0, 58, -10)).pitch(id, &cam, &none), Pitch::Up);
    // The entity's eye stands in for its block when the client has it near.
    let near = |_: Uuid| Some((IVec3::new(0, 64, 10), DVec3::new(0.5, 90.0, 10.5)));
    assert_eq!(at(IVec3::new(0, 64, 10)).pitch(id, &cam, &near), Pitch::Up);
    let far = |_: Uuid| Some((IVec3::new(0, 64, 20), DVec3::new(0.5, 90.0, 20.5)));
    assert_eq!(at(IVec3::new(0, 64, 10)).pitch(id, &cam, &far), Pitch::None);
    // Chunks and azimuths use the horizon: looking up puts it below.
    let chunk = Tracked { icon: Icon::default(), kind: Kind::Chunk(5, 5) };
    assert_eq!(chunk.pitch(id, &camera(cam.pos, 0.0, -60.0), &none), Pitch::Down);
    assert_eq!(chunk.pitch(id, &camera(cam.pos, 0.0, 60.0), &none), Pitch::Up);
    assert_eq!(chunk.pitch(id, &camera(cam.pos, 0.0, 20.0), &none), Pitch::None);
    // The chunk's distance is to its middle block at the viewer's height.
    assert_eq!(chunk.distance_squared(DVec3::new(88.5, 64.0, 88.5)), 0.25);
}

#[test]
fn the_contextual_bar_follows_javas_order() {
    use Contextual::*;
    assert_eq!(contextual(false, false, false, false, false), Empty);
    assert_eq!(contextual(false, false, false, true, false), Experience);
    assert_eq!(contextual(true, false, false, true, false), Locator);
    assert_eq!(contextual(true, false, false, true, true), Experience);
    assert_eq!(contextual(true, false, false, false, true), Locator);
    assert_eq!(contextual(true, true, false, true, false), Locator);
    assert_eq!(contextual(true, true, true, true, true), JumpableVehicle);
    assert_eq!(contextual(false, true, false, true, false), JumpableVehicle);

    let mut x = ExperienceDisplay::default();
    // The progress a player joins with readies the display only.
    x.observe(0.5, 10);
    assert!(!x.recent(10));
    x.observe(0.5, 20);
    assert!(!x.recent(20));
    x.observe(0.6, 30);
    assert!(x.recent(30) && x.recent(129) && !x.recent(130));
    x.show(500);
    assert!(x.recent(599) && !x.recent(600));
    assert_eq!((0..14).map(arrow_frame).collect::<Vec<_>>(), [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1]);
}
