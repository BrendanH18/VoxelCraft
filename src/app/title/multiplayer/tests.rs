//! v1.13 Track 11: the mods of the games on the LAN.

use std::time::Duration;

use voxelcraft::lan::Advertisement;
use voxelcraft::lan::mods::Entry;

use super::*;

/// The announcement says how many mods a game has; one ping gets their
/// names, and only for a game that has any.
#[test]
fn a_lan_games_mods_are_asked_for_once() {
    let gems = Entry { id: "gems".into(), name: "Gems".into(), version: "1.2.0".into(), content: Some(1), code: false };
    let mods = ModList::new(vec![gems], 7);
    let mut host = voxelcraft::lan::headless::generated_host("127.0.0.1:0".parse().unwrap(), 3).unwrap();
    host.status.mods = mods.clone();
    let game = |address, mods: Option<Listed>| Advertisement {
        address,
        name: "A game".into(),
        players: Some((1, 8)),
        version: Some(voxelcraft::lan::GAME_VERSION.into()),
        mods,
        seen: Instant::now(),
    };
    let announced = Listed::of(&mods, false);
    let mut servers = vec![game("127.0.0.1:9".parse().unwrap(), None), game(host.address(), announced.clone())];
    let (mut pinger, mut lan, mut saved) =
        (Pinger::new(), LanMods::default(), Saved::load(Path::new("no such folder")));
    let until = Instant::now() + Duration::from_secs(20);
    while lan.of(&servers[1]).is_none_or(|l| l.list.is_none()) {
        assert!(Instant::now() < until, "the ping");
        pinger.tick(&mut saved, &mut lan, &servers);
        host.step().unwrap();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!((lan.0.len(), pinger.next), (1, 2), "one ping");
    assert_eq!(lan.of(&servers[0]), None);
    let known = lan.of(&servers[1]).unwrap();
    assert_eq!(known.list.as_ref().unwrap().mods()[0].name, "Gems");
    assert!(known.joinable(&mods) && !known.joinable(&ModList::default()));
    // Gone from the LAN, gone from here.
    servers.pop();
    pinger.tick(&mut saved, &mut lan, &servers);
    assert!(lan.0.is_empty());
    // An answer that comes too late is nobody's.
    lan.answered(1, Err(Failure::CantConnect(String::new())));
}
