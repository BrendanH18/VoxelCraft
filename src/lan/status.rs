//! v1.11 Track 3: the status ping behind the Multiplayer screen's saved
//! servers, as Java 26.4 answers and sends it.
//!
//! A client connects and sends [`Packet::StatusRequest`] where a joining
//! client sends [`Packet::Hello`]. The host answers with its status as
//! Java's status JSON (`ServerStatus`: `description`, `players` with a
//! sample of names, `version` and `favicon`), echoes one
//! [`Packet::Ping`] and closes, without admitting a player
//! (`ServerStatusPacketListenerImpl`). The client measures the ping's round
//! trip (`ServerStatusPinger`).
//!
//! A host from before this exchange (protocol 18 and older) refuses the
//! unknown packet by closing the connection. The client then sends such a
//! host a [`Packet::Hello`] with protocol 0, which an older host refuses with
//! its version (`handshake`), and shows that version as incompatible: the
//! part Java's `LegacyServerPinger` plays for servers older than its
//! status protocol.
//!
//! [`Info`] is the one place a host's status comes from (its message of
//! the day, player limit and favicon), so `server.properties` and
//! `server-icon.png` can feed it.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use super::mods::{Listed, ModList};
use super::{Connection, GAME_VERSION, MAX_FRAME, MAX_STATUS_JSON, PROTOCOL, Packet};
use crate::text::Text;

/// `MinecraftServer.MAX_STATUS_PLAYER_SAMPLE`.
pub const SAMPLE: usize = 12;
/// `ServerAddress`'s default port (Guava's `withDefaultPort(25565)`).
pub const DEFAULT_PORT: u16 = 25565;
/// The Multiplayer screen's pings at once (`ServerSelectionList.THREAD_POOL`
/// has five threads).
pub const MAX_PINGS: usize = 5;
/// The longest a whole ping may take, connecting included. Java waits up
/// to 30 seconds for each read (`ReadTimeoutHandler`); VoxelCraft gives up
/// sooner, so a dead address doesn't hold one of the few pinging threads.
pub const PING_TIMEOUT: Duration = Duration::from_secs(10);
/// How long connecting to one address may take.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// The reason a host closes a status connection with
/// (`multiplayer.status.request_handled`).
pub const REQUEST_HANDLED: &str = "Status request has been handled";
/// `ServerStatus.Favicon`'s prefix.
const FAVICON_PREFIX: &str = "data:image/png;base64,";

/// What a host says about itself: its message of the day, player limit,
/// favicon (the bytes of a 64 x 64 PNG) and mods. The desktop host fills it
/// from the world (its name, as the LAN advertisement uses it, and its
/// `icon.png`); the headless host from its fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    /// Java's `motd`: a plain string, in which `§` codes apply.
    pub motd: String,
    pub max_players: usize,
    pub favicon: Option<Vec<u8>>,
    /// v1.13 Track 11: the mods it lists in a guest's handshake too.
    pub mods: ModList,
}

impl Info {
    /// `MinecraftServer.buildServerStatus` for the players online, in join
    /// order: Java's sample of at most [`SAMPLE`] of them (a random run of
    /// the list, shuffled), the current version and the favicon. `seed`
    /// drives the randomness.
    pub fn status(&self, players: &[String], seed: u64) -> Status {
        let mut rng = seed | 1;
        let mut next = |bound: usize| {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            (rng % bound.max(1) as u64) as usize
        };
        let size = players.len().min(SAMPLE);
        let offset = next(players.len() - size + 1);
        let mut sample: Vec<String> = players[offset..offset + size].to_vec();
        // `Util.shuffle`: Fisher-Yates from the end.
        for i in (1..sample.len()).rev() {
            let j = next(i + 1);
            sample.swap(i, j);
        }
        Status { mods: Listed::of(&self.mods, true), ..self.status_with_sample(players.len(), sample) }
    }

    /// `MinecraftServer.buildPlayerStatus` keeps both counts when
    /// `hide-online-players` makes the sample empty. v1.13 Track 11: a
    /// server that hides its players hides its mods' names with them; how
    /// many there are, and whether a player's mods fit, stays.
    pub fn status_with_sample(&self, online: usize, sample: Vec<String>) -> Status {
        Status {
            // `Component.nullToEmpty(motd)`: a literal, sent as a plain
            // string; `§` codes in it apply where it is drawn.
            description: Text::plain(self.motd.clone()),
            players: Some(Players { max: self.max_players as i32, online: online as i32, sample }),
            version: Some(Version { name: GAME_VERSION.into(), protocol: i32::from(PROTOCOL) }),
            favicon: self.favicon.clone(),
            mods: Listed::of(&self.mods, false),
        }
    }
}

/// Java's `ServerStatus`, without what VoxelCraft has no use for
/// (`enforcesSecureChat`, `contact`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub description: Text,
    pub players: Option<Players>,
    pub version: Option<Version>,
    /// A PNG, as the server sent it.
    pub favicon: Option<Vec<u8>>,
    /// v1.13 Track 11: the server's mods; `None` when it has none. Not one of
    /// Java's fields, which ignores it.
    pub mods: Option<Listed>,
}

/// `ServerStatus.Players`; the sample holds names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Players {
    pub max: i32,
    pub online: i32,
    pub sample: Vec<String>,
}

/// `ServerStatus.Version`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub name: String,
    pub protocol: i32,
}

impl Version {
    /// Whether this game can join a host of this version: VoxelCraft's
    /// handshake needs the same protocol and game version (Java compares
    /// only the protocol).
    pub fn compatible(&self) -> bool {
        self.protocol == i32::from(PROTOCOL) && self.name == GAME_VERSION
    }
}

impl Status {
    /// `ServerStatus.CODEC`'s JSON. A favicon that would take the JSON
    /// past [`MAX_STATUS_JSON`] is left out (Java's packet would fail to
    /// encode and close the connection).
    pub fn to_json(&self) -> String {
        let mut o = Map::new();
        o.insert("description".into(), crate::text::to_json(&self.description));
        if let Some(p) = &self.players {
            let sample: Vec<Value> =
                p.sample.iter().map(|n| json!({"id": crate::commands::offline_uuid(n), "name": n})).collect();
            let mut players = json!({"max": p.max, "online": p.online});
            if !sample.is_empty() {
                players["sample"] = Value::Array(sample);
            }
            o.insert("players".into(), players);
        }
        if let Some(v) = &self.version {
            o.insert("version".into(), json!({"name": v.name, "protocol": v.protocol}));
        }
        o.insert("enforcesSecureChat".into(), Value::Bool(false));
        if let Some(mods) = &self.mods {
            o.insert("mods".into(), mods.to_json());
        }
        let without = Value::Object(o.clone()).to_string();
        let Some(icon) = &self.favicon else { return without };
        o.insert("favicon".into(), Value::String(format!("{FAVICON_PREFIX}{}", base64_encode(icon))));
        let with = Value::Object(o).to_string();
        if with.len() <= MAX_STATUS_JSON { with } else { without }
    }

    /// Reads status JSON as Java's lenient codec does: a field that is
    /// missing or doesn't parse is absent (an empty description).
    pub fn from_json(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let Value::Object(o) = v else { return Err("status is not an object".into()) };
        let int = |v: &Value| v.as_i64().and_then(|n| i32::try_from(n).ok());
        let players = o.get("players").and_then(|p| {
            let sample = match p.get("sample") {
                Some(Value::Array(a)) => a
                    .iter()
                    .map(|e| e.get("name").and_then(Value::as_str).map(str::to_owned))
                    .collect::<Option<Vec<_>>>()
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
            Some(Players { max: int(p.get("max")?)?, online: int(p.get("online")?)?, sample })
        });
        let version = o.get("version").and_then(|v| {
            Some(Version { name: v.get("name")?.as_str()?.to_owned(), protocol: int(v.get("protocol")?)? })
        });
        let favicon = o
            .get("favicon")
            .and_then(Value::as_str)
            .and_then(|s| base64_decode(&s.strip_prefix(FAVICON_PREFIX)?.replace('\n', "")));
        let description = o.get("description").and_then(crate::text::from_json).unwrap_or_default();
        let mods = o.get("mods").and_then(Listed::from_json);
        Ok(Self { description, players, version, favicon, mods })
    }
}

/// A status connection's progress on a host, before it has joined.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Exchange {
    /// It asked for the status (`hasRequestedStatus`).
    requested: bool,
}

/// What [`Exchange::answer`] did with a packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Not part of a status exchange: the host handles it (a `Hello`).
    Join,
    /// Answered; the connection stays open for the ping.
    Answered,
    /// Answered and closed, or refused: drop the connection.
    Closed,
}

impl Exchange {
    /// `ServerStatusPacketListenerImpl`: the first status request gets the
    /// status; a second one, or anything but a ping after the first, closes
    /// the connection; a ping is echoed, then the connection closes. The
    /// status is built only when it is sent.
    pub fn answer(&mut self, connection: &mut Connection, packet: &Packet, status: impl FnOnce() -> Status) -> Answer {
        match packet {
            Packet::StatusRequest if !self.requested => {
                self.requested = true;
                match connection.send(Packet::StatusResponse(status().to_json())) {
                    Ok(()) => Answer::Answered,
                    Err(_) => Answer::Closed,
                }
            }
            Packet::Ping(time) => {
                let _ = connection.send(Packet::Ping(*time));
                connection.close(REQUEST_HANDLED);
                Answer::Closed
            }
            _ if self.requested || matches!(packet, Packet::StatusRequest) => {
                connection.close(REQUEST_HANDLED);
                Answer::Closed
            }
            _ => Answer::Join,
        }
    }

    /// Whether this connection is a status exchange, never a player.
    pub fn is_status(&self) -> bool {
        self.requested
    }
}

/// Why a ping found nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The address doesn't parse or resolve (`multiplayer.status.cannot_resolve`).
    UnknownHost,
    /// No connection could be made (`multiplayer.status.cannot_connect`).
    CantConnect(String),
}

/// What a ping learned once connected.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pinged {
    /// The host's status, if it sent one.
    pub status: Option<Status>,
    /// The ping's round trip in milliseconds, if the host echoed it.
    pub ping: Option<u64>,
    /// No status, but an older host named its version when refusing a join.
    pub legacy: Option<Version>,
}

/// Pings `address` (`ServerStatusPinger.pingServer`), blocking for at most
/// [`PING_TIMEOUT`]: run it off the UI thread.
pub fn ping(address: &str) -> Result<Pinged, Failure> {
    let deadline = Instant::now() + PING_TIMEOUT;
    let addresses = resolve(address).ok_or(Failure::UnknownHost)?;
    let (mut stream, at) = connect(&addresses, deadline).map_err(|e| Failure::CantConnect(e.to_string()))?;
    let mut pinged = Pinged::default();
    if let Ok(status) = request_status(&mut stream, deadline) {
        pinged.status = Some(status);
        pinged.ping = measure(&mut stream, deadline).ok();
    } else {
        // `onDisconnect` without a status: the legacy ping.
        drop(stream);
        pinged.legacy = legacy_version(at, deadline);
    }
    Ok(pinged)
}

/// The addresses `text` names, as `ServerAddress.parseString` and the
/// resolver read it (no SRV records): `None` for an invalid address or an
/// unknown host. Joining uses it too, so both read an address alike.
pub fn resolve(text: &str) -> Option<Vec<SocketAddr>> {
    let (host, port) = parse_address(text)?;
    let addresses: Vec<SocketAddr> = (host.as_str(), port).to_socket_addrs().ok()?.take(4).collect();
    (!addresses.is_empty()).then_some(addresses)
}

/// `ServerAddress.parseString` (Guava's `HostAndPort.fromString` with port
/// 25565 by default): `host`, `host:port`, `[v6]` or `[v6]:port`; more
/// than one colon outside brackets is an IPv6 host without a port.
pub fn parse_address(text: &str) -> Option<(String, u16)> {
    let (host, port) = if text.starts_with('[') {
        let colon = text.find(':')?;
        let close = text.rfind(']').filter(|&c| c > colon)?;
        let after = &text[close + 1..];
        let port = if after.is_empty() { None } else { Some(after.strip_prefix(':')?) };
        (&text[1..close], port)
    } else {
        match text.split_once(':') {
            Some((h, p)) if !p.contains(':') => (h, Some(p)),
            _ => (text, None),
        }
    };
    let port = match port {
        None | Some("") => DEFAULT_PORT,
        Some(p) if p.bytes().all(|b| b.is_ascii_digit()) && p.len() <= 10 => {
            u16::try_from(p.parse::<u64>().ok()?).ok()?
        }
        Some(_) => return None,
    };
    valid_host(host).then(|| (host.to_owned(), port))
}

/// `ServerAddress.isValidAddress`: the Done button's rule on Edit Server
/// Info.
pub fn valid_address(text: &str) -> bool {
    parse_address(text).is_some()
}

/// A host `IDN.toASCII` accepts, as near as VoxelCraft checks it: not
/// empty, no spaces or control characters, no label over 63 characters.
fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && !host.chars().any(|c| c.is_whitespace() || c.is_control())
        && host.split('.').all(|label| label.chars().count() <= 63)
}

fn connect(addresses: &[SocketAddr], deadline: Instant) -> io::Result<(TcpStream, SocketAddr)> {
    let mut last = io::Error::new(io::ErrorKind::NotFound, "No address found");
    for &address in addresses {
        let left = deadline.saturating_duration_since(Instant::now()).min(CONNECT_TIMEOUT);
        if left.is_zero() {
            break;
        }
        match TcpStream::connect_timeout(&address, left) {
            Ok(stream) => {
                stream.set_nodelay(true)?;
                return Ok((stream, address));
            }
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn send(stream: &mut TcpStream, packet: &Packet, deadline: Instant) -> io::Result<()> {
    stream.set_write_timeout(Some(left(deadline)?))?;
    stream.write_all(&packet.encode()?)
}

fn left(deadline: Instant) -> io::Result<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() { Err(io::Error::new(io::ErrorKind::TimedOut, "Timed out")) } else { Ok(left) }
}

/// The next whole packet, waiting no later than `deadline`: the timeout is
/// set again before every read, so a host trickling bytes can't hold the
/// ping past it.
fn receive(stream: &mut TcpStream, deadline: Instant) -> io::Result<Packet> {
    let mut read = |mut buf: &mut [u8]| -> io::Result<()> {
        while !buf.is_empty() {
            stream.set_read_timeout(Some(left(deadline)?))?;
            match stream.read(buf) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(n) => buf = &mut buf[n..],
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    };
    let mut len = [0; 4];
    read(&mut len)?;
    let n = u32::from_le_bytes(len) as usize;
    if n == 0 || n > MAX_FRAME {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "frame length outside bounds"));
    }
    let mut frame = vec![0; n];
    read(&mut frame)?;
    Packet::decode(&frame)
}

fn request_status(stream: &mut TcpStream, deadline: Instant) -> io::Result<Status> {
    send(stream, &Packet::StatusRequest, deadline)?;
    match receive(stream, deadline)? {
        Packet::StatusResponse(json) => Status::from_json(&json).map_err(io::Error::other),
        Packet::Disconnect(reason) => Err(io::Error::other(reason)),
        _ => Err(io::Error::other("unexpected packet")),
    }
}

/// The ping's round trip (`handlePongResponse`: now minus the time sent).
fn measure(stream: &mut TcpStream, deadline: Instant) -> io::Result<u64> {
    let start = Instant::now();
    let time = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis() as u64);
    send(stream, &Packet::Ping(time), deadline)?;
    loop {
        match receive(stream, deadline)? {
            Packet::Ping(echo) if echo == time => return Ok(start.elapsed().as_millis() as u64),
            Packet::Disconnect(reason) => return Err(io::Error::other(reason)),
            _ => {}
        }
    }
}

/// Probes to drop when status is disabled, including `legacy_version`'s
/// fallback. A real join still gets the usual version and admission checks.
pub fn is_probe(packet: &Packet) -> bool {
    matches!(packet, Packet::StatusRequest | Packet::Ping(_))
        || matches!(packet, Packet::Hello { protocol: 0, profile, .. } if profile.is_empty())
}

/// A host older than the status exchange: a join with protocol 0, which
/// [`super::handshake`] refuses with the host's version.
fn legacy_version(address: SocketAddr, deadline: Instant) -> Option<Version> {
    let left = deadline.saturating_duration_since(Instant::now()).min(CONNECT_TIMEOUT);
    if left.is_zero() {
        return None;
    }
    let mut stream = TcpStream::connect_timeout(&address, left).ok()?;
    let hello = Packet::Hello { protocol: 0, version: GAME_VERSION.into(), profile: String::new() };
    send(&mut stream, &hello, deadline).ok()?;
    match receive(&mut stream, deadline).ok()? {
        Packet::Disconnect(reason) => parse_mismatch(&reason),
        _ => None,
    }
}

/// The host's version from [`super::handshake`]'s refusal.
fn parse_mismatch(reason: &str) -> Option<Version> {
    let rest = reason.strip_prefix("Version mismatch: host ")?;
    let (name, rest) = rest.split_once(" / protocol ")?;
    let protocol = rest.split(',').next()?.trim().parse().ok()?;
    Some(Version { name: name.to_owned(), protocol })
}

/// The width and height of PNG bytes, from their header (`PngInfo`).
pub fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || bytes[..8] != [0x89, b'P', b'N', b'G', 13, 10, 26, 10] || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let be = |i: usize| u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    Some((be(16), be(20)))
}

/// `MinecraftServer.loadStatusIcon`: the file's bytes if it is a 64 x 64
/// PNG (at most 1 MiB, as the world list reads icons); a problem is
/// logged as Java logs "Couldn't load server icon".
pub fn load_favicon(path: &std::path::Path) -> Option<Vec<u8>> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > 1 << 20 {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    match png_size(&bytes) {
        Some((64, 64)) => Some(bytes),
        size => {
            log::error!("Couldn't load server icon {}: {size:?} is not a 64 x 64 PNG", path.display());
            None
        }
    }
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// `Base64.getEncoder()`: standard, padded.
pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, &b)| n | (u32::from(b) << (16 - 8 * i)));
        for i in 0..4 {
            out.push(if i <= chunk.len() { BASE64[((n >> (18 - 6 * i)) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// `Base64.getDecoder()`: standard, with or without padding; anything else
/// is `None`.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let body = text.strip_suffix("==").or_else(|| text.strip_suffix('=')).unwrap_or(text);
    if body.len() % 4 == 1 || (body.len() != text.len() && !text.len().is_multiple_of(4)) {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() / 4 * 3 + 2);
    for chunk in body.as_bytes().chunks(4) {
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            let v = BASE64.iter().position(|&b| b == c)? as u32;
            n |= v << (18 - 6 * i);
        }
        for i in 0..chunk.len() - 1 {
            out.push((n >> (16 - 8 * i)) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("P{i}")).collect()
    }

    #[test]
    fn packets_encode_and_decode() {
        let status = Info { motd: "§aHello".into(), max_players: 9, favicon: Some(vec![1, 2, 3]), ..Info::default() }
            .status(&names(2), 7);
        for packet in [Packet::StatusRequest, Packet::StatusResponse(status.to_json()), Packet::Ping(u64::MAX - 3)] {
            let bytes = packet.encode().unwrap();
            assert_eq!(u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize, bytes.len() - 4);
            let decoded = Packet::decode(&bytes[4..]).unwrap();
            assert_eq!(decoded.encode().unwrap(), bytes);
        }
        assert_eq!(Packet::StatusRequest.encode().unwrap()[4], 50);
        assert_eq!(Packet::StatusResponse("{}".into()).encode().unwrap()[4], 51);
        assert_eq!(Packet::Ping(1).encode().unwrap()[4], 52);
        assert!(Packet::StatusResponse(String::new()).encode().is_err());
        assert!(Packet::StatusResponse("x".repeat(MAX_STATUS_JSON + 1)).encode().is_err());
        assert!(Packet::decode(&[52, 1, 2]).is_err(), "a short ping");
        assert!(Packet::decode(&[50, 0]).is_err(), "a request carries nothing");
    }

    #[test]
    fn status_json_is_javas_and_reads_back() {
        let info = Info {
            motd: "A §lbold§r server".into(),
            max_players: 20,
            favicon: Some(vec![0x89, b'P', 7]),
            ..Info::default()
        };
        let status = info.status(&names(3), 1);
        let v: Value = serde_json::from_str(&status.to_json()).unwrap();
        assert_eq!(v["version"], json!({"name": GAME_VERSION, "protocol": PROTOCOL}));
        assert_eq!((v["players"]["max"].clone(), v["players"]["online"].clone()), (json!(20), json!(3)));
        assert_eq!(v["players"]["sample"].as_array().unwrap().len(), 3);
        assert_eq!(v["players"]["sample"][0]["id"].as_str().unwrap().len(), 36);
        assert_eq!(v["description"], json!("A §lbold§r server"));
        assert_eq!(v["favicon"], json!("data:image/png;base64,iVAH"));
        assert_eq!(v.get("mods"), None, "nothing about mods without any");
        let back = Status::from_json(&status.to_json()).unwrap();
        assert_eq!(back, Status { description: crate::text::from_json(&v["description"]).unwrap(), ..status.clone() });
        assert!(back.version.as_ref().unwrap().compatible());
        // Java's other fields and odd ones are ignored; broken ones are absent.
        let back = Status::from_json(r#"{"description":{"text":"Hi","color":"gold"},"players":{"max":"x"},"version":{"name":"26.4","protocol":775},"favicon":"data:image/jpeg;base64,AA==","contact":"x"}"#).unwrap();
        assert_eq!(back.description.as_str(), "Hi");
        assert!(back.description.is_styled());
        assert_eq!((back.players, back.favicon), (None, None));
        assert!(!back.version.unwrap().compatible());
        assert!(Status::from_json("[]").is_err());
        assert_eq!(Status::from_json("{}").unwrap(), Status::default());
        // A favicon too large for the packet is left out.
        let huge = Info { favicon: Some(vec![0; MAX_STATUS_JSON]), ..info }.status(&[], 1);
        assert!(!huge.to_json().contains("favicon"));
    }

    #[test]
    fn the_sample_is_at_most_twelve_names_from_the_list() {
        let players = names(30);
        for seed in 0..50 {
            let status = Info::default().status(&players, seed);
            let p = status.players.unwrap();
            assert_eq!((p.online, p.sample.len()), (30, SAMPLE));
            let mut sorted = p.sample.clone();
            sorted.sort();
            sorted.dedup();
            assert_eq!(sorted.len(), SAMPLE, "no name twice");
            assert!(p.sample.iter().all(|n| players.contains(n)));
        }
        let p = Info::default().status(&names(3), 9).players.unwrap();
        let mut sample = p.sample;
        sample.sort();
        assert_eq!(sample, names(3), "everyone when there are few");
        assert!(Info::default().status(&[], 9).players.unwrap().sample.is_empty());
    }

    #[test]
    fn addresses_parse_as_javas_server_address() {
        let p = |s: &str| parse_address(s);
        assert_eq!(p("example.com"), Some(("example.com".into(), 25565)));
        assert_eq!(p("example.com:4000"), Some(("example.com".into(), 4000)));
        assert_eq!(p("example.com:"), Some(("example.com".into(), 25565)));
        assert_eq!(p("127.0.0.1:0"), Some(("127.0.0.1".into(), 0)));
        assert_eq!(p("[::1]:25"), Some(("::1".into(), 25)));
        assert_eq!(p("[::1]"), Some(("::1".into(), 25565)));
        assert_eq!(p("::1"), Some(("::1".into(), 25565)), "an IPv6 host has no port without brackets");
        for bad in ["", ":25565", "host:65536", "host:-1", "host:+5", "host:x", "a b", "[::1]x", "[nocolon]", "a\u{7}b"]
        {
            assert_eq!(p(bad), None, "{bad:?}");
        }
        assert!(!valid_address(&format!("{}.com", "a".repeat(64))));
        assert!(valid_address(&format!("{}.com", "a".repeat(63))));
    }

    #[test]
    fn base64_matches_javas_encoder() {
        for (bytes, text) in [(&b""[..], ""), (b"f", "Zg=="), (b"fo", "Zm8="), (b"foo", "Zm9v"), (b"foob", "Zm9vYg==")]
        {
            assert_eq!(base64_encode(bytes), text);
            assert_eq!(base64_decode(text).as_deref(), Some(bytes));
        }
        assert_eq!(base64_decode("Zm8").as_deref(), Some(&b"fo"[..]), "padding is optional");
        assert_eq!(base64_decode("Zm9v!A=="), None);
        assert_eq!(base64_decode("Z"), None);
    }

    #[test]
    fn png_headers_give_their_size() {
        let mut png = vec![0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 13];
        png.extend(b"IHDR");
        png.extend(64u32.to_be_bytes());
        png.extend(32u32.to_be_bytes());
        assert_eq!(png_size(&png), Some((64, 32)));
        assert_eq!(png_size(&png[..20]), None);
        assert_eq!(png_size(b"GIF89a.................."), None);
    }

    #[test]
    fn mismatch_reasons_name_the_hosts_version() {
        let reason = "Version mismatch: host 1.10.0 / protocol 18, client 1.11.0 / protocol 0";
        assert_eq!(parse_mismatch(reason), Some(Version { name: "1.10.0".into(), protocol: 18 }));
        assert_eq!(parse_mismatch("Server full"), None);
    }

    /// A host that knows nothing of status (protocol 18): it can't decode
    /// the request and closes, as the desktop host did (with "Connection
    /// lost") or as the headless host did (silently), then refuses the
    /// protocol 0 join with its version.
    #[test]
    fn an_older_host_shows_as_incompatible_without_hanging() {
        for silent in [false, true] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let host = std::thread::spawn(move || {
                for _ in 0..2 {
                    let (stream, _) = listener.accept().unwrap();
                    let mut c = Connection::new(stream).unwrap();
                    let started = Instant::now();
                    loop {
                        let packets = c.poll().unwrap();
                        if let Some(packet) = packets.first() {
                            if matches!(packet, Packet::StatusRequest) {
                                // The old decoder's "unknown packet".
                                if !silent {
                                    c.close("Connection lost");
                                }
                                break;
                            }
                            let reason = match super::super::handshake(packet) {
                                Err(e) => e.replace(
                                    &format!("host {GAME_VERSION} / protocol {PROTOCOL}"),
                                    "host 1.9.0 / protocol 17",
                                ),
                                Ok(_) => "joined".into(),
                            };
                            c.close(&reason);
                            break;
                        }
                        assert!(started.elapsed() < Duration::from_secs(20));
                        std::thread::sleep(Duration::from_millis(2));
                    }
                }
            });
            let started = Instant::now();
            let pinged = ping(&address.to_string()).unwrap();
            host.join().unwrap();
            assert!(started.elapsed() < PING_TIMEOUT);
            assert_eq!(pinged.status, None);
            assert_eq!(pinged.legacy, Some(Version { name: "1.9.0".into(), protocol: 17 }), "silent: {silent}");
            assert!(!pinged.legacy.unwrap().compatible());
        }
    }

    /// A host trickling a frame a byte at a time can't hold a read past
    /// its deadline: the timeout is set again before every read.
    #[test]
    fn a_trickling_host_cannot_outlast_the_deadline() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let host = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            // A frame that takes a minute, a byte every 50 ms until the
            // reader leaves.
            let mut bytes = 1200u32.to_le_bytes().to_vec();
            bytes.resize(1204, 0);
            for b in bytes {
                if stream.write_all(&[b]).is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let mut stream = TcpStream::connect(address).unwrap();
        let started = Instant::now();
        let read = receive(&mut stream, started + Duration::from_millis(300));
        // `TimedOut` from the deadline, or a read's own timeout as it ends
        // (`WouldBlock` on Unix).
        let kind = read.err().map(|e| e.kind());
        assert!(matches!(kind, Some(io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock)), "{kind:?}");
        assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
        drop(stream);
        host.join().unwrap();
    }

    #[test]
    fn nothing_listening_and_unknown_hosts_fail() {
        // The near end of an open connection: its port is taken, so no other
        // test can listen there, and nothing does.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let taken = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let deaf = taken.local_addr().unwrap();
        assert!(matches!(ping(&deaf.to_string()), Err(Failure::CantConnect(_))));
        assert_eq!(ping("no such host"), Err(Failure::UnknownHost));
        assert_eq!(ping("host.invalid:1"), Err(Failure::UnknownHost));
    }
}
