//! v1.11 Track 3: a headless host answers the Multiplayer screen's status
//! ping (Java's `ServerStatusPacketListenerImpl`) without admitting a
//! player.

use std::time::{Duration, Instant};

use voxelcraft::lan::status::{self, Info, Status};
use voxelcraft::lan::{Connection, GAME_VERSION, PROTOCOL, Packet, headless};

fn host() -> headless::HeadlessHost {
    headless::generated_host("127.0.0.1:0".parse().unwrap(), 7).unwrap()
}

/// Steps the host until `check` takes one of the client's packets, or the
/// connection ends (`None`).
fn until(
    host: &mut headless::HeadlessHost,
    client: &mut Connection,
    mut check: impl FnMut(&Packet) -> bool,
) -> Option<Packet> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        host.step().unwrap();
        match client.poll() {
            Ok(packets) => {
                if let Some(p) = packets.into_iter().find(|p| check(p)) {
                    return Some(p);
                }
            }
            Err(_) => return None,
        }
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_status_ping_reports_the_host_and_admits_no_one() {
    let mut host = host();
    host.status = Info {
        motd: "§6Gold§r rush".into(),
        max_players: 20,
        favicon: Some(vec![0x89, b'P', b'N', b'G']),
        ..Info::default()
    };
    // One player joins first, so the count and sample have someone in them.
    let mut player = Connection::connect(host.address(), "Builder").unwrap();
    until(&mut host, &mut player, |p| matches!(p, Packet::Welcome { .. })).unwrap();
    assert_eq!(host.players.len(), 1);

    // The Multiplayer screen's ping, on its own thread as the screen runs it.
    let address = host.address().to_string();
    let pinger = std::thread::spawn(move || status::ping(&address));
    let deadline = Instant::now() + Duration::from_secs(10);
    while !pinger.is_finished() {
        host.step().unwrap();
        let _ = player.poll();
        assert!(Instant::now() < deadline, "the ping timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
    let pinged = pinger.join().unwrap().expect("the host answers");
    let status = pinged.status.expect("a status");
    assert_eq!(status.description.as_str(), "Gold rush");
    assert!(status.description.is_styled(), "§ codes in the message of the day apply");
    let players = status.players.unwrap();
    assert_eq!((players.online, players.max, players.sample), (1, 20, vec!["Builder".to_string()]));
    let version = status.version.unwrap();
    assert_eq!((version.name.as_str(), version.protocol), (GAME_VERSION, i32::from(PROTOCOL)));
    assert!(version.compatible());
    assert_eq!(status.favicon, Some(vec![0x89, b'P', b'N', b'G']));
    assert!(pinged.ping.is_some(), "the ping was echoed");
    assert_eq!(pinged.legacy, None);
    // Nobody joined: the player list is as it was, and no chat line went out.
    for _ in 0..20 {
        host.step().unwrap();
    }
    assert_eq!(host.players.keys().collect::<Vec<_>>(), ["Builder"]);
}

#[test]
fn the_exchange_follows_javas_order_and_closes() {
    let mut host = host();
    let mut client = Connection::new(std::net::TcpStream::connect(host.address()).unwrap()).unwrap();
    client.send(Packet::StatusRequest).unwrap();
    let Some(Packet::StatusResponse(json)) = until(&mut host, &mut client, |p| matches!(p, Packet::StatusResponse(_)))
    else {
        panic!("no status")
    };
    let status = Status::from_json(&json).unwrap();
    assert_eq!(status.description.as_str(), "A VoxelCraft Server");
    let players = status.players.unwrap();
    assert_eq!((players.online, players.max), (0, headless::MAX_PLAYERS as i32));
    // The ping is echoed, then the host closes with Java's reason.
    client.send(Packet::Ping(0x1234_5678_9abc)).unwrap();
    let mut echoed = false;
    let reason = until(&mut host, &mut client, |p| {
        echoed |= matches!(p, Packet::Ping(0x1234_5678_9abc));
        matches!(p, Packet::Disconnect(_))
    });
    assert!(echoed);
    assert!(matches!(reason, Some(Packet::Disconnect(r)) if r == status::REQUEST_HANDLED));
    assert!(host.players.is_empty());

    // A second request on one connection is refused (`hasRequestedStatus`),
    // and so is a join after a status request.
    for second in [
        Packet::StatusRequest,
        Packet::Hello { protocol: PROTOCOL, version: GAME_VERSION.into(), profile: "Late".into() },
    ] {
        let mut client = Connection::new(std::net::TcpStream::connect(host.address()).unwrap()).unwrap();
        client.send(Packet::StatusRequest).unwrap();
        until(&mut host, &mut client, |p| matches!(p, Packet::StatusResponse(_))).unwrap();
        client.send(second).unwrap();
        let reason = until(&mut host, &mut client, |p| matches!(p, Packet::Disconnect(_)));
        assert!(matches!(reason, Some(Packet::Disconnect(r)) if r == status::REQUEST_HANDLED));
    }
    assert!(host.players.is_empty(), "a status connection never joins");
}

#[test]
fn a_full_host_still_answers_status_pings() {
    let mut host = host();
    let mut players: Vec<Connection> =
        (0..headless::MAX_PLAYERS).map(|i| Connection::connect(host.address(), &format!("P{i}")).unwrap()).collect();
    let deadline = Instant::now() + Duration::from_secs(20);
    while host.players.len() < headless::MAX_PLAYERS {
        host.step().unwrap();
        for p in &mut players {
            let _ = p.poll();
        }
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
    let mut client = Connection::new(std::net::TcpStream::connect(host.address()).unwrap()).unwrap();
    client.send(Packet::StatusRequest).unwrap();
    let Some(Packet::StatusResponse(json)) = until(&mut host, &mut client, |p| matches!(p, Packet::StatusResponse(_)))
    else {
        panic!("no status")
    };
    let p = Status::from_json(&json).unwrap().players.unwrap();
    assert_eq!((p.online, p.max), (headless::MAX_PLAYERS as i32, headless::MAX_PLAYERS as i32));
    // A ninth player is still refused.
    let mut late = Connection::connect(host.address(), "Late").unwrap();
    let reason = until(&mut host, &mut late, |p| matches!(p, Packet::Disconnect(_)));
    assert!(matches!(reason, Some(Packet::Disconnect(r)) if r == "Server full"));
}
