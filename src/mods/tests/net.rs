//! v1.13 Track 11: `net` in a running mod: what it may send, and what
//! messages from others can't do to it. The games' tests are in
//! `src/app/mods/tests/net.rs`.

use super::*;
use crate::mods::ops::net::{self, Client, Inbox};

fn client(name: &str, mods: &[&str]) -> Client {
    let mods = Arc::new(mods.iter().map(|m| (*m).to_owned()).collect());
    Client { uuid: events::player_uuid(name), name: name.into(), mods }
}

#[test]
fn a_mod_sends_each_player_only_so_much() {
    let f = Folder::new("net-send");
    f.code("puppet", &puppet());
    let mods = f.start();
    let clients = Arc::new(vec![client("Alex", &["puppet"]), client("Bare", &["other"]), client("Sam", &["puppet"])]);
    with_game(|mut game| {
        game.view.clients = clients;
        let mut send = |to: Option<&str>, data: Value| {
            let mut request = json!({"op": "net.send", "channel": "puppet:a", "data": data});
            if let Some(name) = to {
                request["to"] = events::player_uuid(name).into();
            }
            mods.refill();
            op(&mods, request, Some(game.lend())).unwrap().as_u64().unwrap()
        };
        assert_eq!((0..100).map(|_| send(Some("Alex"), json!(1))).sum::<u64>(), 64);
        assert_eq!((send(None, json!(2)), send(Some("Bare"), json!(3))), (1, 0), "Sam's room is another");
        let sent = net::take(&mods);
        assert_eq!(sent.iter().filter(|m| m.player == "Alex").count(), 64);
        let last = sent.last().unwrap();
        assert_eq!((&*last.player, &*last.channel, &*last.data), ("Sam", "puppet:a", "2"));
        assert_eq!(net::take(&mods), []);
        mods.begin_tick();
        assert_eq!((0..100).map(|_| send(Some("Alex"), json!(1))).sum::<u64>(), 16);
        // Long ones run out by their size.
        let long = json!("x".repeat(limits::NET_BYTES - 2));
        for _ in 0..4 {
            mods.begin_tick();
        }
        assert_eq!((0..20).map(|_| send(Some("Sam"), long.clone())).sum::<u64>(), 8);
    });
    assert!(mods.is_running("puppet"));
}

#[test]
fn others_cant_use_up_a_mods_fuel() {
    let f = Folder::new("net-fuel");
    let spend = "(global.set $n (i32.const 0))
        (loop $l (global.set $n (i32.add (global.get $n) (i32.const 1)))
            (br_if $l (i32.lt_u (global.get $n) (i32.const 4000000))))";
    f.code("busy", &module("", spend));
    let mods = f.start();
    let fuel = || mods.0.as_ref().unwrap().running().unwrap().slots[0].fuel;
    let mut inbox = Inbox::default();
    let mut heard = 0;
    for tick in 0..60 {
        mods.begin_tick();
        for _ in 0..3 {
            inbox.receive(&mods, "Alex", "uuid", "busy:a", "1");
        }
        let before = fuel();
        mods.deliver(None);
        heard += u32::from(fuel() < before);
        assert!(mods.is_running("busy"), "stopped at tick {tick}");
    }
    assert!(heard >= 5, "{heard}");
}

#[test]
fn messages_leave_room_for_the_games_own_events() {
    let f = Folder::new("net-queue");
    f.code("good", &recorder(json!({"events": ["chat"]}), ""));
    let mods = f.start();
    let taken = (0..limits::QUEUE).filter(|i| mods.post_message("good", || json!({"n": i}))).count();
    assert_eq!(taken, limits::QUEUE / 2);
    for i in 0..limits::QUEUE / 2 {
        mods.post(Event::Chat, || json!({"n": i}));
    }
    mods.deliver(None);
    let heard = heard(&mods, "good");
    assert_eq!(heard.len(), limits::QUEUE);
    assert_eq!(heard.iter().filter(|e| e["event"] == "chat").count(), limits::QUEUE / 2);
    assert!(mods.post_message("good", || json!({})), "and there is room again");
}
