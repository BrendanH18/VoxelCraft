//! v1.8 Track 5 (DEF-03): styled text across the game's boundaries: a LAN
//! guest gets the host's chat with its styles (`Packet::StyledChat`, tag
//! 25), and boss bar names, scoreboard display names, team prefixes and
//! suffixes and number formats keep their styles through a save and a
//! load. See `docs/verification/2026-12-07-v1.8-track-5-styled-text.md`.
use std::net::{TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use voxelcraft::bossbar::BossBars;
use voxelcraft::lan::{Connection, MAX_STYLED_CHAT, Packet, chat_packet};
use voxelcraft::scoreboard::{Criterion, NumberFormat, Scoreboard};
use voxelcraft::text::{self, ClickEvent, GOLD, HoverEvent, RED, Style, Text};

/// A line with every kind of style: colours, formats, a shadow colour, a
/// click, a hover, an insertion and a key bind.
fn rich_line() -> Text {
    let mut line = Text::styled("<Ada> ", Style::default());
    line.push("bold ", &Style::color(GOLD).with_bold(true));
    line.push(
        "link",
        &Style {
            underlined: Some(true),
            click: Some(Arc::new(ClickEvent::OpenUrl("https://example.org".into()))),
            hover: Some(Arc::new(HoverEvent::ShowText(Text::colored("opens a page", RED)))),
            insertion: Some(Arc::from("ins")),
            shadow_color: Some(0x8000_00FF),
            ..Style::default()
        },
    );
    line.push(" ", &text::EMPTY);
    line.append(&Text::keybind("key.jump", &Style { obfuscated: Some(true), ..Style::default() }));
    line
}

fn pair() -> (Connection, Connection) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let guest = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (host, _) = listener.accept().unwrap();
    (Connection::new(host).unwrap(), Connection::new(guest).unwrap())
}

fn receive(connection: &mut Connection) -> Packet {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(packet) = connection.poll().unwrap().into_iter().next() {
            return packet;
        }
        assert!(Instant::now() < deadline, "nothing arrived");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// The host sends styled lines as component JSON, which the guest reads
/// back with every style; plain lines still go as `Packet::Chat`.
#[test]
fn lan_guests_get_chat_with_its_styles() {
    let (mut host, mut guest) = pair();
    let line = rich_line();
    host.send(chat_packet(&line)).unwrap();
    host.flush().unwrap();
    let Packet::StyledChat(json) = receive(&mut guest) else { panic!("not styled chat") };
    let got = text::decode(&json);
    assert_eq!(got, line);
    assert_eq!(got.style_at(6).color, Some(GOLD));
    assert_eq!(got.style_at(11).click.as_deref(), Some(&ClickEvent::OpenUrl("https://example.org".into())));
    assert_eq!(got.style_at(11).shadow_color, Some(0x8000_00FF));
    assert!(got.has_keybinds(), "the guest shows its own key");

    // A `§` code's style reaches the guest as the style it set.
    host.send(chat_packet(&Text::legacy("<Ada> §cred"))).unwrap();
    host.flush().unwrap();
    let Packet::StyledChat(json) = receive(&mut guest) else { panic!("not styled chat") };
    let got = text::decode(&json);
    assert_eq!(got.as_str(), "<Ada> red");
    assert_eq!(got.style_at(7).color, Some(RED));

    host.send(chat_packet(&Text::from("<Ada> plain"))).unwrap();
    host.flush().unwrap();
    assert!(matches!(receive(&mut guest), Packet::Chat(s) if s == "<Ada> plain"));
}

/// A styled line too big for its packet goes as its words, cut to
/// `Packet::Chat`'s 1024 bytes; a packet past the limit won't encode.
#[test]
fn styled_chat_keeps_within_its_limits() {
    let huge = Text::colored(&"x".repeat(MAX_STYLED_CHAT), GOLD);
    let Packet::Chat(words) = chat_packet(&huge) else { panic!("too big to style") };
    assert_eq!(words.len(), 1024);
    assert!(Packet::StyledChat("x".repeat(MAX_STYLED_CHAT + 1)).encode().is_err());
    let encoded = Packet::StyledChat(text::encode(&rich_line())).encode().unwrap();
    assert_eq!(encoded[4], 25, "tag 25");
    assert!(
        matches!(Packet::decode(&encoded[4..]).unwrap(), Packet::StyledChat(json) if json == text::encode(&rich_line()))
    );
}

/// `/bossbar` names keep their styles through the world's save.
#[test]
fn boss_bar_names_keep_their_styles_through_a_save() {
    let mut bars = BossBars::default();
    let name = rich_line();
    assert!(bars.add("minecraft:boss", name.clone()));
    assert!(bars.add("minecraft:plain", "Plain"));
    let saved = bars.serialize();
    let loaded = BossBars::deserialize(&saved);
    assert_eq!(loaded.get("minecraft:boss").unwrap().name, name);
    assert!(!loaded.get("minecraft:plain").unwrap().name.is_styled());
    // What a LAN guest's snapshot carries of a bar.
    bars.add_player("minecraft:boss", "Ada");
    let shown = bars.shown_to("Ada");
    let back = voxelcraft::bossbar::Shown::from_json(&shown[0].to_json()).unwrap();
    assert_eq!(back.name, name);
}

/// Objective display names, a score's display name and number format, and
/// team display names, prefixes and suffixes keep their styles through a
/// save (`ScoreboardSaveData`) and a load.
#[test]
fn scoreboard_text_keeps_its_styles_through_a_save() {
    let mut board = Scoreboard::default();
    let title = Text::styled("Kills", Style::color(GOLD).with_bold(true));
    board.add_objective("kills", Criterion::from_name("dummy").unwrap(), title.clone());
    let shown_as = Text::colored("The Ada", RED);
    board.set("Ada", "kills", 3, None);
    // `/scoreboard players display name`.
    board.entry("Ada", "kills").display = Some(shown_as.clone());
    board.entry("Ada", "kills").format = Some(NumberFormat::Fixed(Text::styled("three", Style::italic())));
    board.objective_mut("kills").unwrap().format = Some(NumberFormat::Styled(Style::color(0x123456).with_bold(true)));
    let team = board.add_team("red");
    team.display_name = Text::colored("Red Team", RED);
    team.prefix = Text::styled("[R] ", Style::color(GOLD));
    team.suffix = Text::styled(" !", Style::default().with_italic(true));
    board.join("Ada", "red");

    let loaded = Scoreboard::from_json(&board.to_json());
    let o = loaded.objective("kills").unwrap();
    assert_eq!(o.display_name, title);
    assert_eq!(o.format, Some(NumberFormat::Styled(Style::color(0x123456).with_bold(true))));
    let score = loaded.score("Ada", "kills").unwrap();
    assert_eq!(score.display.as_ref(), Some(&shown_as));
    assert_eq!(score.format, Some(NumberFormat::Fixed(Text::styled("three", Style::italic()))));
    let team = loaded.team("red").unwrap();
    assert_eq!(team.display_name, Text::colored("Red Team", RED));
    assert_eq!(team.prefix, Text::styled("[R] ", Style::color(GOLD)));
    assert_eq!(team.suffix.style_at(1).italic, Some(true));
    // `formatNameForTeam`: prefix, name and suffix, each with its own.
    let decorated = loaded.decorated_text("Ada");
    assert_eq!(decorated.as_str(), "[R] Ada !");
    assert_eq!(decorated.style_at(0).color, Some(GOLD));
    // `getFormattedDisplayName`: brackets in the team's colour (none here),
    // the display name with its own colour and the team's name to hover.
    let formatted = team.formatted_text();
    assert_eq!(formatted.as_str(), "[Red Team]");
    assert_eq!(formatted.style_at(1).color, Some(RED));
    assert_eq!(formatted.style_at(1).insertion.as_deref(), Some("red"));
}
