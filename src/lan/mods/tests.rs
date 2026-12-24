//! The list, the comparison, and both decoders against anything a hostile
//! other side could send.

use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant};

use super::*;
use crate::lan::status::{Info, Status};
use crate::lan::{GAME_VERSION, MAX_FRAME, MAX_STATUS_JSON, PROTOCOL};

fn entry(id: &str, version: &str, content: Option<u128>) -> Entry {
    Entry { id: id.into(), name: id.to_uppercase(), version: version.into(), content, code: true }
}

fn list(mods: &[(&str, &str, Option<u128>)]) -> ModList {
    let mods: Vec<Entry> = mods.iter().map(|(id, v, c)| entry(id, v, *c)).collect();
    // As the real one: it follows from the mods with content.
    let content: Vec<_> = mods.iter().filter(|m| m.content.is_some()).map(|m| m.id.clone()).collect();
    let numbering = if content.is_empty() { 0 } else { content::registry::hash(&content.join(" ")) };
    ModList::new(mods, numbering)
}

/// A frame's payload.
fn bytes(packet: &Packet) -> Vec<u8> {
    packet.encode().unwrap()[4..].to_vec()
}

fn decode_list(bytes: &[u8]) -> io::Result<ModList> {
    match Packet::decode(bytes)? {
        Packet::HostMods(list) | Packet::GuestMods(list) => Ok(list),
        _ => Err(bad("another packet")),
    }
}

/// A small deterministic generator (SplitMix64), so a failure repeats.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

#[test]
fn equal_content_fits_and_mods_without_any_are_the_hosts_business() {
    let host = list(&[("gems", "1.2.0", Some(7)), ("chat", "1.0.0", None)]);
    for guest in [
        list(&[("gems", "1.2.0", Some(7))]),
        list(&[("gems", "1.2.0", Some(7)), ("chat", "2.0.0", None), ("map", "1.0.0", None)]),
    ] {
        assert_eq!(Mismatch::between(&host, &guest), None);
        assert_eq!(host.content_key(), guest.content_key());
    }
    assert_eq!(Mismatch::between(&ModList::default(), &list(&[("map", "1.0.0", None)])), None);
    assert_eq!(list(&[("map", "1.0.0", None)]).content_key(), None);
}

#[test]
fn every_kind_of_mismatch_is_named_with_what_to_do() {
    let host = list(&[
        ("gems", "1.2.0", Some(1)),
        ("ores", "2.0.0", Some(2)),
        ("same", "1.0.0", Some(3)),
        ("half", "1.0.0", None),
        ("plain", "1.0.0", None),
    ]);
    let guest = list(&[
        ("ores", "1.9.0", Some(2)),
        ("same", "1.0.0", Some(4)),
        ("half", "1.0.0", Some(5)),
        ("mine", "0.1.0", Some(6)),
        ("plain", "3.0.0", None),
    ]);
    let found = Mismatch::between(&host, &guest).unwrap();
    let ids = |mods: &[Entry]| mods.iter().map(|m| m.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&found.missing), ["gems"]);
    assert_eq!(
        found.versions.iter().map(|(h, g)| (&*h.version, &*g.version)).collect::<Vec<_>>(),
        [("2.0.0", "1.9.0")]
    );
    assert_eq!(ids(&found.different), ["same", "half"]);
    assert_eq!(ids(&found.extra), ["mine"]);
    assert!(!found.numbering, "only said when nothing else explains it");
    assert_eq!(
        found.line(),
        "missing gems 1.2.0; another version: ores 1.9.0 instead of 2.0.0; \
         other blocks or items in same 1.0.0, half 1.0.0; not on the server: mine 0.1.0"
    );
    assert_eq!(found.reason(), format!("Your mods don't match the server's: {}", found.line()));
    let shown: Vec<String> = (found.sections().into_iter())
        .flat_map(|s| [vec![s.heading.to_owned()], s.mods, vec![s.advice.to_owned()]].concat())
        .collect();
    assert_eq!(
        shown,
        [
            "You don't have:",
            "GEMS 1.2.0 (gems)",
            "Install them, in these versions.",
            "In another version:",
            "ORES (ores): the server has 2.0.0, you have 1.9.0",
            "Install the server's versions.",
            "In the same version with other blocks or items:",
            "SAME 1.0.0 (same)",
            "HALF 1.0.0 (half)",
            "Get the server's own copies of them.",
            "The server doesn't have:",
            "MINE 0.1.0 (mine)",
            "Turn them off or remove them.",
        ]
    );
}

#[test]
fn equal_mods_with_other_numbers_are_refused_too() {
    let host = list(&[("gems", "1.0.0", Some(1))]);
    let guest = ModList { numbering: host.numbering ^ 1, ..host.clone() };
    let found = Mismatch::between(&host, &guest).unwrap();
    assert_eq!(*found, Mismatch { numbering: true, ..Mismatch::default() });
    assert!(found.line().contains("other numbers"));
    assert_eq!(found.sections().len(), 1);
    assert_ne!(host.content_key(), guest.content_key());
}

/// The server list decides by one number what the handshake decides by the
/// whole lists. They must never disagree.
#[test]
fn the_content_key_says_what_the_comparison_says() {
    let mut rng = Rng(1);
    let mut some = [0, 0];
    for _ in 0..20_000 {
        let mut random = || {
            let mut mods = Vec::new();
            for id in ["aa", "bb", "cc"] {
                if rng.below(4) > 0 {
                    let version = ["1.0.0", "1.0.1"][usize::from(rng.below(6) == 0)];
                    let content = [None, Some(1), Some(1), Some(1), Some(1), Some(2)][rng.below(6)];
                    mods.push((id, version, content));
                }
            }
            list(&mods)
        };
        let (host, guest) = (random(), random());
        // Which mods without content there are must make no difference.
        let fits = Mismatch::between(&host, &guest).is_none();
        assert_eq!(fits, host.content_key() == guest.content_key(), "{host:?}\n{guest:?}");
        some[usize::from(fits)] += 1;
    }
    assert!(some[0] > 500 && some[1] > 500, "{some:?}");
}

#[test]
fn a_long_mismatch_stays_short_in_the_log_and_whole_on_screen() {
    let wide = "\u{10348}".repeat(64);
    let mods: Vec<Entry> = (0..64)
        .map(|i| Entry {
            id: format!("mod_{i:02}_{}", "x".repeat(25)),
            name: wide.clone(),
            version: wide.clone(),
            content: Some(i),
            code: false,
        })
        .collect();
    let host = ModList::new(mods, 1);
    let found = Mismatch::between(&host, &ModList::default()).unwrap();
    assert_eq!(found.missing.len(), 64);
    assert!(found.line().ends_with(" and 56 more") && !found.line().contains('\n'));
    let reason = found.reason();
    assert!(reason.len() <= 1024 && reason.ends_with("..."), "{}", reason.len());
    Packet::Disconnect(reason).encode().unwrap();
    assert_eq!(found.sections()[0].mods.len(), 64);
    // The largest list goes through the largest frame many times over.
    let sent = bytes(&Packet::HostMods(host.clone()));
    assert!(sent.len() < MAX_FRAME / 4, "{}", sent.len());
    assert_eq!(decode_list(&sent).unwrap(), host);
    // And into a status, with room for the rest of it.
    let info = Info { motd: "m".repeat(200), mods: host.clone(), ..Info::default() };
    let status = info.status(&(0..12).map(|i| format!("Player{i}")).collect::<Vec<_>>(), 1);
    let json = status.to_json();
    assert!(json.len() < MAX_STATUS_JSON, "{}", json.len());
    let back = Status::from_json(&json).unwrap().mods.unwrap();
    assert_eq!((back.count, back.content), (64, host.content_key()));
    assert_eq!(
        back.list.unwrap().mods().iter().map(|m| &m.id).collect::<Vec<_>>(),
        host.mods.iter().map(|m| &m.id).collect::<Vec<_>>()
    );
}

#[test]
fn names_lose_what_could_fake_a_line_or_a_colour() {
    assert_eq!(clean("  Gems\n[INFO] §cred\u{1b}[31m\u{202e}evil\u{7f} "), "Gems[INFO] cred[31mevil");
    assert_eq!(clean(&"é".repeat(500)).chars().count(), 64);
    let mut nasty = list(&[("gems", "1.0.0", Some(1))]);
    nasty.mods[0].name = "§\u{0}\u{200b}".into();
    nasty.mods[0].version = "1.0.0\r\n§4Stopping the server".into();
    let back = decode_list(&bytes(&Packet::HostMods(nasty))).unwrap();
    assert_eq!((&*back.mods[0].name, &*back.mods[0].version), ("gems", "1.0.04Stopping the server"));
    let json = json!({"count": 1, "list": [{"id": "gems", "name": "a\nb", "version": "§1", "content": "zz"}]});
    let read = Listed::from_json(&json).unwrap().list.unwrap();
    assert_eq!((&*read.mods[0].name, &*read.mods[0].version, read.mods[0].content), ("ab", "1", None));
}

#[test]
fn lists_that_lie_about_themselves_are_refused() {
    let good = list(&[("gems", "1.0.0", Some(1)), ("chat", "1.0.0", None)]);
    let sent = bytes(&Packet::GuestMods(good.clone()));
    assert_eq!((sent[0], decode_list(&sent).unwrap()), (63, good.clone()));
    assert_eq!(bytes(&Packet::HostMods(good))[0], 62);
    for cut in 0..sent.len() {
        assert!(Packet::decode(&sent[..cut]).is_err(), "cut at {cut}");
    }
    let mut longer = sent.clone();
    longer.push(0);
    assert!(Packet::decode(&longer).is_err());
    // More mods than there are, more than there may be.
    for count in [3, 64, 65, 255] {
        let mut lying = sent.clone();
        lying[1] = count;
        assert!(Packet::decode(&lying).is_err(), "{count} mods");
    }
    // The first mod's flags are at 18 and its id's length at 19.
    let mut flags = sent.clone();
    flags[18] = 4;
    assert!(Packet::decode(&flags).is_err());
    let mut id = sent.clone();
    id[19..21].copy_from_slice(&u16::MAX.to_le_bytes());
    assert!(Packet::decode(&id).is_err());
    let mut id = sent.clone();
    id[21] = b'G';
    assert!(Packet::decode(&id).is_err(), "not an id");
    let twice = list(&[("gems", "1.0.0", Some(1)), ("gems", "1.0.0", Some(1))]);
    assert!(Packet::decode(&bytes(&Packet::HostMods(twice))).is_err());
    let many: Vec<Entry> = (0..65).map(|i| entry(&format!("m{i}"), "1", None)).collect();
    assert!(Packet::HostMods(ModList::new(many, 0)).encode().is_err());
}

#[test]
fn messages_round_trip_within_their_limits() {
    let message = |channel: &str, data: String| Packet::ModMessage { channel: channel.into(), data };
    let longest = format!("\"{}\"", "x".repeat(limits::NET_BYTES - 2));
    for (channel, data) in [("gems:a", "null".to_owned()), ("gems:shop/open-1.b_2", longest)] {
        let sent = bytes(&message(channel, data.clone()));
        assert_eq!(sent[0], 64);
        match Packet::decode(&sent).unwrap() {
            Packet::ModMessage { channel: c, data: d } => assert_eq!((&*c, d), (channel, data)),
            _ => panic!("another packet"),
        }
    }
    assert!(message("gems:a", "x".repeat(limits::NET_BYTES + 1)).encode().is_err());
    let name = "n".repeat(limits::NET_CHANNEL_CHARS + 1);
    for bad in ["", "gems", "gems:", ":a", "Gems:a", "gems:A", "gems:a b", "gems:a:b", "g:a", "minecraft:a"] {
        assert_eq!(channel_mod(bad), None, "{bad}");
        assert!(message(bad, String::new()).encode().is_err());
    }
    assert_eq!(channel_mod(&format!("gems:{name}")), None);
    // The same by hand, for the decoder.
    let raw = |channel: &[u8], data: &[u8]| {
        let mut out = vec![64];
        out.extend_from_slice(&(channel.len() as u16).to_le_bytes());
        out.extend_from_slice(channel);
        out.extend_from_slice(data);
        Packet::decode(&out)
    };
    assert!(raw(b"gems:a", b"1").is_ok());
    assert!(raw(b"gems", b"1").is_err());
    assert!(raw(b"gems:a", &vec![b' '; limits::NET_BYTES + 1]).is_err());
    assert!(raw(b"gems:a", b"\xff").is_err());
    assert!(raw(&[b'a'; 2_000], b"1").is_err());
}

/// Random bytes, and good packets with bytes changed, cut or added: every
/// decoder says yes or no, and what it lets through is within bounds.
#[test]
fn no_bytes_get_past_the_decoders() {
    let mut rng = Rng(2);
    let good = [
        bytes(&Packet::HostMods(list(&[
            ("gems", "1.0.0", Some(1)),
            ("chat", "1.0.0", None),
            ("ores", "2.1.0", Some(9)),
        ]))),
        bytes(&Packet::GuestMods(ModList::default())),
        bytes(&Packet::ModMessage { channel: "gems:a".into(), data: r#"{"a":[1,2,"é"]}"#.into() }),
    ];
    let mut passed = 0;
    for round in 0..60_000 {
        let mut sent = if round % 4 == 0 {
            let mut random: Vec<u8> = (0..rng.below(200)).map(|_| rng.next() as u8).collect();
            random.insert(0, 62 + rng.below(3) as u8);
            random
        } else {
            good[rng.below(good.len())].clone()
        };
        for _ in 0..rng.below(4) {
            let at = rng.below(sent.len());
            match rng.below(4) {
                0 => sent.truncate(at.max(1)),
                1 => sent.insert(at.max(1), rng.next() as u8),
                2 => sent[at] = rng.next() as u8,
                _ => sent[at] = [0, 1, 64, 65, 127, 255][rng.below(6)],
            }
        }
        let tag = sent[0];
        match Packet::decode(&sent) {
            Ok(Packet::HostMods(l) | Packet::GuestMods(l)) => {
                passed += 1;
                assert!(l.mods.len() <= limits::MODS);
                for m in &l.mods {
                    assert!(valid_id(&m.id));
                    for text in [&m.name, &m.version] {
                        assert!(text.chars().count() <= 64 && !text.contains(['§', '\n']), "{text:?}");
                    }
                }
                // Whatever came, it can be compared and shown.
                let found = Mismatch::between(&l, &ModList::default());
                assert!(found.is_none_or(|f| f.reason().len() <= 1024 && f.sections().len() <= 5));
            }
            Ok(Packet::ModMessage { channel, data }) => {
                passed += 1;
                assert!(channel_mod(&channel).is_some() && data.len() <= limits::NET_BYTES);
            }
            Ok(_) => assert!(!(62..=64).contains(&tag)),
            Err(_) => {}
        }
        // The two texts forms of a status and an announcement.
        let text = String::from_utf8_lossy(&sent);
        if let Some(l) = Listed::from_tag(&text) {
            assert!(l.count <= 9999);
        }
        let _ = crate::lan::parse_advertisement(&format!("[VX1][MOTD]a[/MOTD][AD]1[/AD][M]{text}[/M]"));
        let json = json!({"count": rng.next(), "content": text, "list": [{"id": text}, text, null, 5]});
        if let Some(l) = Listed::from_json(&json) {
            assert!(l.list.is_none_or(|l| l.mods.len() <= 1));
        }
    }
    assert!(passed > 5_000, "only {passed} were good");
}

#[test]
fn an_announcement_carries_the_count_and_the_key() {
    let mods = list(&[("gems", "1.0.0", Some(1)), ("chat", "1.0.0", None)]);
    let listed = Listed::of(&mods, false).unwrap();
    assert!(listed.joinable(&mods) && !listed.joinable(&ModList::default()));
    let text =
        format!("[VX1][MOTD]{}[/MOTD][AD]25565[/AD][P]9/9[/P][V]1.13.0[/V]{}", "\u{10348}".repeat(64), listed.to_tag());
    assert!(text.len() <= 512, "{}", text.len());
    let (.., found) = crate::lan::parse_advertisement(&text).unwrap();
    assert_eq!(found, Some(listed));
    let plain = Listed::of(&list(&[("chat", "1.0.0", None)]), false).unwrap();
    assert_eq!(plain.to_tag(), "[M]1[/M]");
    assert!(plain.joinable(&ModList::default()));
    for bad in ["", "x", "-1", "1/", "1/zz", "1/2/3"] {
        assert_eq!(Listed::from_tag(bad), None, "{bad:?}");
    }
    assert_eq!(Listed::of(&ModList::default(), true), None);
}

#[test]
fn a_server_that_hides_its_players_hides_its_mods_names() {
    let mods = list(&[("gems", "1.0.0", Some(1)), ("chat", "1.0.0", None)]);
    let info = Info { mods: mods.clone(), ..Info::default() };
    let open = Status::from_json(&info.status(&[], 1).to_json()).unwrap().mods.unwrap();
    assert_eq!(open.list.as_ref().unwrap().mods().len(), 2);
    assert_eq!(
        Mismatch::between(open.list.as_ref().unwrap(), &ModList::default()).unwrap().line(),
        "missing gems 1.0.0"
    );
    let hidden = info.status_with_sample(3, Vec::new()).to_json();
    assert!(!hidden.contains("gems") && !hidden.contains("chat"), "{hidden}");
    let hidden = Status::from_json(&hidden).unwrap().mods.unwrap();
    assert_eq!((hidden.count, &hidden.list), (2, &None));
    assert!(hidden.joinable(&mods) && !hidden.joinable(&ModList::default()));
}

/// Two ends of a real connection: the guest's with `mods`, and the host's.
fn connected(mods: ModList) -> (Connection, Connection) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let guest = Connection::connect_with(listener.local_addr().unwrap(), "Alex", mods).unwrap();
    (guest, Connection::new(listener.accept().unwrap().0).unwrap())
}

/// Polls until something arrives, or the connection ends.
fn next(c: &mut Connection) -> io::Result<Vec<Packet>> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let packets = c.poll()?;
        if !packets.is_empty() {
            return Ok(packets);
        }
        assert!(Instant::now() < deadline, "nothing came");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn welcome() -> Packet {
    Packet::Welcome { seed: 1, generation: 1, dimension: "overworld".into(), id: 1, options: Default::default() }
}

/// Runs a host's gate against a real guest until it decides.
fn decide(host: &mut Connection, guest: &mut Connection, ours: &ModList) -> (Gate, Gated) {
    let mut gate = Gate::default();
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        for packet in host.poll().unwrap() {
            match gate.answer(host, packet, ours) {
                Gated::Wait => {}
                done => return (gate, done),
            }
        }
        let _ = guest.poll().map(|packets| assert!(packets.iter().all(|p| matches!(p, Packet::Disconnect(_)))));
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_guest_whose_mods_fit_joins_and_the_game_sees_nothing_of_the_exchange() {
    for mods in [ModList::default(), list(&[("gems", "1.0.0", Some(1)), ("chat", "1.0.0", None)])] {
        let (mut guest, mut host) = connected(mods.clone());
        let (gate, done) = decide(&mut host, &mut guest, &mods);
        assert!(matches!(done, Gated::Join(Packet::Hello { .. })));
        assert_eq!(gate.mods, mods);
        assert_eq!(gate.mods.halves().len(), mods.mods().len());
        host.send(Packet::Dimensions(String::new())).unwrap();
        host.send(welcome()).unwrap();
        host.flush().unwrap();
        assert!(matches!(next(&mut guest).unwrap()[..], [Packet::Welcome { .. }]));
        assert_eq!(guest.host_mods(), Some(&mods));
        assert!(guest.take_refusal().is_none());
        assert!(guest.host_dimensions().unwrap().custom().is_empty());
        // Neither list may change after joining.
        host.send(Packet::HostMods(mods)).unwrap();
        host.flush().unwrap();
        assert!(next(&mut guest).is_err());
    }
}

/// A game sends its input every tick, however long the host takes.
#[test]
fn what_a_guest_sends_early_arrives_after_its_mods() {
    let mods = list(&[("gems", "1.0.0", Some(1))]);
    let (mut guest, mut host) = connected(mods.clone());
    for text in ["one", "two"] {
        guest.send(Packet::Command(text.into())).unwrap();
        guest.flush().unwrap();
    }
    // As a host's loop: what comes with the list is read after it.
    let (mut gate, mut got) = (Gate::default(), Vec::new());
    let deadline = Instant::now() + Duration::from_secs(10);
    while got.len() < 4 {
        assert!(Instant::now() < deadline, "{got:?}");
        for packet in host.poll().unwrap() {
            match gate.answer(&mut host, packet, &mods) {
                Gated::Wait => {}
                Gated::Join(Packet::Hello { .. }) => {
                    got.push("hello".to_owned());
                    guest.send(Packet::Command("three".into())).unwrap();
                }
                Gated::Join(Packet::Command(text)) => got.push(text),
                _ => panic!("another packet"),
            }
        }
        let _ = guest.poll().unwrap();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(got, ["hello", "one", "two", "three"]);
    assert_eq!(guest.queued_bytes(), 0);
    // It counts as queued, so it can't grow without end, and leaving early
    // doesn't wait for it.
    let (mut guest, mut host) = connected(mods);
    let full = (0..1_000_000).find(|_| guest.send(Packet::Command("x".repeat(1_000))).is_err());
    assert!(full.is_some_and(|n| n < 3_000), "{full:?}");
    guest.close("Player left");
    let got = next(&mut host).unwrap();
    assert!(matches!(&got[..], [Packet::Hello { .. }, ..]));
    assert!(got[1..].iter().all(|p| matches!(p, Packet::Disconnect(_))));
}

#[test]
fn both_sides_refuse_and_nothing_of_the_world_is_sent() {
    let ours = list(&[("gems", "1.0.0", Some(1))]);
    let (mut guest, mut host) = connected(list(&[("mine", "0.1.0", Some(2))]));
    let (_, done) = decide(&mut host, &mut guest, &ours);
    let Gated::Refused { reason, line: Some(line) } = done else { panic!("let in") };
    assert_eq!(line, "missing gems 1.0.0; not on the server: mine 0.1.0");
    assert_eq!(reason, format!("Your mods don't match the server's: {line}"));
    // The guest had refused by itself, before the host could.
    let found = guest.take_refusal().expect("the guest's own refusal");
    assert_eq!(found.line(), line);
    assert!(guest.poll().is_err());
}

/// Protocol 25 requires both lists even when they are empty.
#[test]
fn a_host_cannot_skip_the_mod_exchange() {
    for early in [welcome(), Packet::Dimensions(String::new()), Packet::Chat("hi".into())] {
        let (mut guest, mut host) = connected(ModList::default());
        host.send(early).unwrap();
        host.flush().unwrap();
        assert!(next(&mut guest).is_err());
        assert!(guest.host_mods().is_none() && guest.host_dimensions().is_none());
    }
    // A single read can contain several complete frames. A host can't
    // already have our reply if both packets arrived in the same read.
    let (mut guest, _host) = connected(ModList::default());
    assert!(guest.join(vec![Packet::HostMods(ModList::default()), Packet::Dimensions(String::new())]).is_err());
    assert!(guest.host_mods().is_none() && guest.host_dimensions().is_none());
}

#[test]
fn a_guest_needs_checked_dimensions_before_the_first_welcome() {
    for packet in [welcome(), Packet::Dimensions("null".into()), Packet::Chat("joined".into())] {
        let (mut guest, mut host) = connected(ModList::default());
        assert!(matches!(decide(&mut host, &mut guest, &ModList::default()).1, Gated::Join(_)));
        host.send(packet).unwrap();
        host.flush().unwrap();
        assert!(next(&mut guest).is_err());
        assert!(guest.host_dimensions().is_none());
        assert!(guest.send(Packet::Command("view 2".into())).is_err());
        assert!(guest.poll().is_err());
    }
}

/// Another version is told so before a word about mods, whatever number the
/// protocol has.
#[test]
fn the_version_comes_first() {
    let mods = list(&[("gems", "1.0.0", Some(1))]);
    for (protocol, version) in [(PROTOCOL - 1, GAME_VERSION), (PROTOCOL + 1, GAME_VERSION), (PROTOCOL, "0.1.0")] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut guest = Connection::new(TcpStream::connect(listener.local_addr().unwrap()).unwrap()).unwrap();
        let mut host = Connection::new(listener.accept().unwrap().0).unwrap();
        let hello = Packet::Hello { protocol, version: version.into(), profile: "Alex".into() };
        let Gated::Refused { reason, line } = Gate::default().answer(&mut host, hello, &mods) else {
            panic!("not refused");
        };
        assert!(reason.starts_with("Version mismatch") && line.is_none(), "{reason}");
        host.close(&reason);
        assert!(matches!(&next(&mut guest).unwrap()[..], [Packet::Disconnect(r)] if *r == reason));
    }
}

#[test]
fn a_guest_that_answers_with_something_else_is_refused() {
    for packet in
        [Packet::Chat("hi".into()), Packet::Command("op Alex".into()), Packet::Dimensions(String::new()), welcome()]
    {
        let (mut guest, mut host) = connected(ModList::default());
        let mut gate = Gate::default();
        let hello = next(&mut host).unwrap().remove(0);
        assert!(gate.is_fresh());
        assert!(matches!(gate.answer(&mut host, hello, &ModList::default()), Gated::Wait));
        assert_eq!((gate.is_fresh(), gate.name()), (false, Some("Alex")));
        assert!(matches!(gate.answer(&mut host, packet, &ModList::default()), Gated::Refused { line: None, .. }));
        let _ = guest.poll();
    }
    // A list before the greeting is no greeting.
    let (_guest, mut host) = connected(ModList::default());
    let early = Packet::GuestMods(ModList::default());
    assert!(matches!(Gate::default().answer(&mut host, early, &ModList::default()), Gated::Refused { .. }));
}
