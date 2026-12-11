//! v1.11 Track 2: a dedicated server's operators, whitelist and bans
//! ([verification record](../../docs/verification/2026-12-11-v1.11-track-2-players-permissions.md)).
//!
//! Java 26.4's `StoredUserList` files in the server's folder, in its JSON
//! layout (Gson's pretty printing): `ops.json` (`ServerOpListEntry`),
//! `whitelist.json` (`UserWhiteListEntry`), `banned-players.json`
//! (`UserBanListEntry`) and `banned-ips.json` (`IpBanListEntry`). Players
//! are keyed by the offline-mode UUID Java derives from the name
//! (`UUIDUtil.createOfflinePlayerUUID`), since VoxelCraft has no accounts.
//!
//! Also here, as plain functions over the lists: who may join
//! (`PlayerList.canPlayerLogin`), spawn protection
//! (`DedicatedServer.isUnderSpawnProtection`) and the idle timeout
//! (`ServerGamePacketListenerImpl.tick`).

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use glam::IVec3;
use serde_json::Value;
use voxelcraft::commands::offline_uuid;

use super::server::Config;

/// `multiplayer.disconnect.banned.reason.default`.
pub(super) const DEFAULT_BAN_REASON: &str = "Banned by an operator.";

/// Which of Java's four lists a [`StoredList`] is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Ops,
    Whitelist,
    Bans,
    IpBans,
}

impl Kind {
    pub(super) fn file(self) -> &'static str {
        match self {
            Kind::Ops => "ops.json",
            Kind::Whitelist => "whitelist.json",
            Kind::Bans => "banned-players.json",
            Kind::IpBans => "banned-ips.json",
        }
    }

    /// `DedicatedPlayerList`'s warning when the file can't be read.
    fn load_warning(self) -> &'static str {
        match self {
            Kind::Ops => "Failed to load operators list",
            Kind::Whitelist => "Failed to load white-list",
            Kind::Bans => "Failed to load user banlist",
            Kind::IpBans => "Failed to load ip banlist",
        }
    }
}

/// `BanListEntry`: when, by whom, until when and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Ban {
    /// Seconds since the epoch.
    pub created: i64,
    /// `source`: the banning source's text name (`Server` for the
    /// console), `(Unknown)` when the file has none.
    pub source: String,
    /// `expires`: `None` is `forever`.
    pub expires: Option<i64>,
    /// `reason`: `None` shows [`DEFAULT_BAN_REASON`].
    pub reason: Option<String>,
}

impl Ban {
    pub(super) fn new(now: i64, source: &str, reason: Option<String>) -> Self {
        Self { created: now, source: source.to_string(), expires: None, reason }
    }

    /// `BanListEntry.getReasonMessage`.
    pub(super) fn reason_text(&self) -> &str {
        self.reason.as_deref().unwrap_or(DEFAULT_BAN_REASON)
    }
}

/// One entry of any of the lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Entry {
    /// The player's UUID (`uuid`), or the banned IP (`ip`).
    pub key: String,
    /// The player's name; empty for an IP ban.
    pub name: String,
    /// An operator's `level` (0 to 4) and `bypassesPlayerLimit`.
    pub level: u8,
    pub bypasses_player_limit: bool,
    /// A ban's details.
    pub ban: Option<Ban>,
}

impl Entry {
    /// A player's entry, keyed by the offline UUID of `name`.
    pub(super) fn player(name: &str) -> Self {
        Self { key: offline_uuid(name), name: name.to_string(), level: 0, bypasses_player_limit: false, ban: None }
    }

    /// An IP ban's entry.
    pub(super) fn ip(ip: &str, ban: Ban) -> Self {
        Self { key: ip.to_string(), name: String::new(), level: 0, bypasses_player_limit: false, ban: Some(ban) }
    }

    /// `BanListEntry.getDisplayName`: the player's name, or the IP.
    pub(super) fn display_name(&self) -> &str {
        if self.name.is_empty() { &self.key } else { &self.name }
    }

    /// `StoredUserEntry`'s constructor from JSON: `None` (the entry is
    /// skipped, as Java skips a null user) without its key fields.
    fn from_json(kind: Kind, v: &Value) -> Option<Self> {
        let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        let (key, name) = if kind == Kind::IpBans {
            // Keyed as admission and `/pardon-ip` spell an address
            // ([`ip_text`]), so a ban Java wrote in full IPv6 matches.
            let ip = text("ip")?;
            (ip.parse().map_or(ip, ip_text), String::new())
        } else {
            // `NameAndId.fromJson`: both fields, and a UUID that parses.
            let uuid = text("uuid")?;
            (parse_uuid(&uuid)?, text("name")?)
        };
        let mut entry = Self { key, name, level: 0, bypasses_player_limit: false, ban: None };
        match kind {
            Kind::Ops => {
                // `PermissionLevel.byId`, 0 when missing.
                entry.level = v.get("level").and_then(Value::as_i64).map_or(0, |l| l.clamp(0, 4) as u8);
                entry.bypasses_player_limit = v.get("bypassesPlayerLimit").and_then(Value::as_bool).unwrap_or(false);
            }
            Kind::Whitelist => {}
            Kind::Bans | Kind::IpBans => {
                // `BanListEntry(user, object)`: a date that doesn't parse is
                // now (`created`) or never (`expires`).
                let now = now_secs();
                entry.ban = Some(Ban {
                    created: text("created").and_then(|d| parse_date(&d)).unwrap_or(now),
                    source: text("source").unwrap_or_else(|| "(Unknown)".into()),
                    expires: text("expires").and_then(|d| parse_date(&d)),
                    reason: text("reason"),
                });
            }
        }
        Some(entry)
    }

    /// `serialize`, in Java's field order.
    fn fields(&self, kind: Kind) -> Vec<(&'static str, Field)> {
        let mut out = Vec::new();
        if kind == Kind::IpBans {
            out.push(("ip", Field::Str(self.key.clone())));
        } else {
            out.push(("uuid", Field::Str(self.key.clone())));
            out.push(("name", Field::Str(self.name.clone())));
        }
        if kind == Kind::Ops {
            out.push(("level", Field::Int(i64::from(self.level))));
            out.push(("bypassesPlayerLimit", Field::Bool(self.bypasses_player_limit)));
        }
        if let Some(ban) = &self.ban {
            let offset = local_offset();
            out.push(("created", Field::Str(format_date(ban.created, offset))));
            out.push(("source", Field::Str(ban.source.clone())));
            let expires = ban.expires.map_or_else(|| "forever".to_string(), |e| format_date(e, offset));
            out.push(("expires", Field::Str(expires)));
            // Gson leaves a null `reason` out.
            if let Some(reason) = &ban.reason {
                out.push(("reason", Field::Str(reason.clone())));
            }
        }
        out
    }

    fn expired(&self, now: i64) -> bool {
        self.ban.as_ref().and_then(|b| b.expires).is_some_and(|e| e < now)
    }
}

enum Field {
    Str(String),
    Int(i64),
    Bool(bool),
}

/// A UUID in Java's `UUID.fromString` text, lower-cased as `toString`
/// writes it, or `None`.
fn parse_uuid(text: &str) -> Option<String> {
    let parts: Vec<&str> = text.split('-').collect();
    let sizes = [8, 4, 4, 4, 12];
    let ok = parts.len() == 5
        && parts.iter().zip(sizes).all(|(p, n)| p.len() == n && p.bytes().all(|b| b.is_ascii_hexdigit()));
    ok.then(|| text.to_ascii_lowercase())
}

/// A list and the file it is kept in (`StoredUserList`).
#[derive(Clone, Debug)]
pub(super) struct StoredList {
    pub kind: Kind,
    /// `None` keeps the list in memory only (tests).
    path: Option<PathBuf>,
    pub entries: Vec<Entry>,
}

impl StoredList {
    pub(super) fn new(kind: Kind) -> Self {
        Self { kind, path: None, entries: Vec::new() }
    }

    /// Reads the list from `dir`, creating an empty file when there is none
    /// (as `DedicatedPlayerList` saves each list after loading it). A file
    /// that can't be read is logged and the list starts empty; the file is
    /// left as it is until the list next changes.
    pub(super) fn load(kind: Kind, dir: &Path) -> Self {
        let path = dir.join(kind.file());
        let mut list = Self { kind, path: Some(path.clone()), entries: Vec::new() };
        match std::fs::read_to_string(&path) {
            Ok(text) => match list.read(&text) {
                Ok(()) => {}
                Err(e) => log::warn!("{}: {e}", kind.load_warning()),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => list.save(),
            Err(e) => log::warn!("{}: {e}", kind.load_warning()),
        }
        list
    }

    /// `StoredUserList.load` from the file's text: a JSON array of objects
    /// (`null` is empty); entries without their key fields are skipped.
    pub(super) fn read(&mut self, text: &str) -> Result<(), String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        self.entries.clear();
        let items = match v {
            Value::Null => return Ok(()),
            Value::Array(items) => items,
            _ => return Err("Expected a JSON array".into()),
        };
        let mut entries = Vec::new();
        for item in &items {
            if !item.is_object() {
                return Err(format!("Expected entry to be a JsonObject, was {item}"));
            }
            if let Some(entry) = Entry::from_json(self.kind, item) {
                // Keyed as Java's map is: a later duplicate replaces.
                entries.retain(|e: &Entry| e.key != entry.key);
                entries.push(entry);
            }
        }
        self.entries = entries;
        Ok(())
    }

    /// Java's text of the list: Gson's pretty printing (two-space indent,
    /// `[]` when empty, HTML characters escaped, no final newline).
    pub(super) fn to_json(&self) -> String {
        if self.entries.is_empty() {
            return "[]".into();
        }
        let objects: Vec<String> = self
            .entries
            .iter()
            .map(|e| {
                let fields: Vec<String> = e
                    .fields(self.kind)
                    .into_iter()
                    .map(|(k, v)| {
                        let v = match v {
                            Field::Str(s) => gson_string(&s),
                            Field::Int(n) => n.to_string(),
                            Field::Bool(b) => b.to_string(),
                        };
                        format!("    \"{k}\": {v}")
                    })
                    .collect();
                format!("  {{\n{}\n  }}", fields.join(",\n"))
            })
            .collect();
        format!("[\n{}\n]", objects.join(",\n"))
    }

    /// `StoredUserList.save`; a failure is logged, as Java's callers log
    /// it. The list is written beside the file and moved over it, so a
    /// failed write leaves the old file whole.
    pub(super) fn save(&self) {
        let Some(path) = &self.path else { return };
        let temp = path.with_extension("json.tmp");
        let written = std::fs::write(&temp, self.to_json()).and_then(|()| std::fs::rename(&temp, path));
        if let Err(e) = written {
            let _ = std::fs::remove_file(&temp);
            log::warn!("Could not save {}: {e}", self.kind.file());
        }
    }

    /// `get` (with `removeExpired`).
    pub(super) fn get(&mut self, key: &str) -> Option<&Entry> {
        self.remove_expired();
        self.entries.iter().find(|e| e.key == key)
    }

    /// `removeExpired`: bans past their `expires` are dropped (in memory,
    /// as Java's are, until the list is next saved).
    pub(super) fn remove_expired(&mut self) {
        let now = now_secs();
        self.entries.retain(|e| !e.expired(now));
    }

    pub(super) fn contains(&self, key: &str) -> bool {
        self.entries.iter().any(|e| e.key == key)
    }

    /// `add`: false (nothing saved) when the same entry is there already.
    pub(super) fn add(&mut self, entry: Entry) -> bool {
        if self.entries.contains(&entry) {
            return false;
        }
        match self.entries.iter_mut().find(|e| e.key == entry.key) {
            Some(old) => *old = entry,
            None => self.entries.push(entry),
        }
        self.save();
        true
    }

    /// `remove`: false when there was no such entry.
    pub(super) fn remove(&mut self, key: &str) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.key != key);
        let removed = self.entries.len() != before;
        if removed {
            self.save();
        }
        removed
    }

    /// The players' names (`getUserList`), in the list's order.
    pub(super) fn names(&self) -> Vec<String> {
        self.entries.iter().map(|e| e.display_name().to_string()).collect()
    }
}

/// Gson's string: JSON escaping plus its HTML-safe escapes.
fn gson_string(s: &str) -> String {
    let json = serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into());
    json.replace('<', "\\u003c")
        .replace('>', "\\u003e")
        .replace('&', "\\u0026")
        .replace('=', "\\u003d")
        .replace('\'', "\\u0027")
}

/// The four lists (`DedicatedPlayerList`).
#[derive(Clone, Debug)]
pub(super) struct Lists {
    pub ops: StoredList,
    pub whitelist: StoredList,
    pub bans: StoredList,
    pub ip_bans: StoredList,
}

impl Default for Lists {
    fn default() -> Self {
        Self {
            ops: StoredList::new(Kind::Ops),
            whitelist: StoredList::new(Kind::Whitelist),
            bans: StoredList::new(Kind::Bans),
            ip_bans: StoredList::new(Kind::IpBans),
        }
    }
}

/// Why a player can't join, as `canPlayerLogin` returns it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Refusal {
    Banned(String),
    NotWhitelisted,
    IpBanned(String),
    Full,
}

impl Refusal {
    /// The text the player's disconnect screen shows (en_us.json).
    pub(super) fn text(&self) -> String {
        match self {
            Refusal::Banned(text) | Refusal::IpBanned(text) => text.clone(),
            Refusal::NotWhitelisted => "You are not white-listed on this server!".into(),
            Refusal::Full => "The server is full!".into(),
        }
    }
}

impl Lists {
    /// Reads the four files in the server's folder, creating any missing.
    pub(super) fn load(dir: &Path) -> Self {
        Self {
            bans: StoredList::load(Kind::Bans, dir),
            ip_bans: StoredList::load(Kind::IpBans, dir),
            ops: StoredList::load(Kind::Ops, dir),
            whitelist: StoredList::load(Kind::Whitelist, dir),
        }
    }

    /// An operator's level (`ServerOpListEntry.permissions`), `None` for
    /// a player who isn't one.
    pub(super) fn op_level(&self, name: &str) -> Option<u8> {
        let key = offline_uuid(name);
        self.ops.entries.iter().find(|e| e.key == key).map(|e| e.level)
    }

    pub(super) fn is_op(&self, name: &str) -> bool {
        self.op_level(name).is_some()
    }

    pub(super) fn whitelisted(&self, name: &str) -> bool {
        self.whitelist.contains(&offline_uuid(name))
    }

    /// `PlayerList.canPlayerLogin` with `DedicatedPlayerList`'s rules, in
    /// Java's order: banned, not whitelisted (operators always are), IP
    /// banned, then full (`online` players already on) unless the operator
    /// `bypassesPlayerLimit`.
    pub(super) fn can_login(
        &mut self,
        name: &str,
        ip: Option<IpAddr>,
        online: usize,
        config: &Config,
    ) -> Result<(), Refusal> {
        let key = offline_uuid(name);
        if let Some(ban) = self.bans.get(&key).and_then(|e| e.ban.clone()) {
            return Err(Refusal::Banned(ban_message("You are banned from this server.", &ban)));
        }
        if config.white_list && !self.is_op(name) && !self.whitelisted(name) {
            return Err(Refusal::NotWhitelisted);
        }
        if let Some(ip) = ip
            && let Some(ban) = self.ip_bans.get(&ip_text(ip)).and_then(|e| e.ban.clone())
        {
            return Err(Refusal::IpBanned(ban_message("Your IP address is banned from this server.", &ban)));
        }
        let bypass = self.ops.entries.iter().any(|e| e.key == key && e.bypasses_player_limit);
        if online >= config.max_players as usize && !bypass {
            return Err(Refusal::Full);
        }
        Ok(())
    }
}

/// `multiplayer.disconnect.banned.reason` (or `banned_ip.reason`) and its
/// `.expiration` line.
fn ban_message(first: &str, ban: &Ban) -> String {
    let mut text = format!("{first}\nReason: {}", ban.reason_text());
    if let Some(expires) = ban.expires {
        text.push_str(&format!("\nYour ban will be removed on {}", format_expiry(expires, local_offset())));
    }
    text
}

/// An IP as `IpBanList.getIpFromAddress` keys it.
pub(super) fn ip_text(ip: IpAddr) -> String {
    match ip {
        IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or_else(|| v6.to_string(), |v4| v4.to_string()),
        IpAddr::V4(v4) => v4.to_string(),
    }
}

/// `DedicatedServer.isUnderSpawnProtection`: in the spawn's level, with at
/// least one operator, for a player who isn't one, within `radius` blocks
/// of the spawn on both horizontal axes (a square), when the radius is
/// above 0.
pub(super) fn under_spawn_protection(
    pos: IVec3,
    spawn: IVec3,
    radius: u32,
    spawn_level: bool,
    any_ops: bool,
    op: bool,
) -> bool {
    if !spawn_level || !any_ops || op || radius == 0 {
        return false;
    }
    let distance = (pos.x - spawn.x).unsigned_abs().max((pos.z - spawn.z).unsigned_abs());
    distance <= radius
}

/// `ServerGamePacketListenerImpl.tick`'s idle kick: `idle` since the
/// player's last action is past `minutes` (0 never kicks).
pub(super) fn idle_too_long(idle: Duration, minutes: u32) -> bool {
    minutes > 0 && idle > Duration::from_secs(u64::from(minutes) * 60)
}

/// Seconds since the epoch.
pub(super) fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn local_offset() -> i64 {
    super::title::worlds::local_offset().unwrap_or(0)
}

/// `BanListEntry.DATE_FORMAT`, `yyyy-MM-dd HH:mm:ss Z`, in the server's
/// time zone (`offset` seconds east of UTC).
pub(super) fn format_date(secs: i64, offset: i64) -> String {
    let (y, mo, d, h, mi, s) = civil_time(secs + offset);
    let sign = if offset < 0 { '-' } else { '+' };
    let off = offset.abs() / 60;
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}:{s:02} {sign}{:02}{:02}", off / 60, off % 60)
}

/// `PlayerList.BAN_DATE_FORMAT`, `yyyy-MM-dd 'at' HH:mm:ss z`; the zone as
/// Java writes one without a name (`GMT+01:00`), `UTC` at 0.
fn format_expiry(secs: i64, offset: i64) -> String {
    let (y, mo, d, h, mi, s) = civil_time(secs + offset);
    let zone = if offset == 0 {
        "UTC".to_string()
    } else {
        let off = offset.abs() / 60;
        format!("GMT{}{:02}:{:02}", if offset < 0 { '-' } else { '+' }, off / 60, off % 60)
    };
    format!("{y:04}-{mo:02}-{d:02} at {h:02}:{mi:02}:{s:02} {zone}")
}

fn civil_time(local: i64) -> (i64, i64, i64, i64, i64, i64) {
    let (y, mo, d) = crate::update::backup::civil(local.div_euclid(86_400));
    let t = local.rem_euclid(86_400);
    (y, mo, d, t / 3600, t / 60 % 60, t % 60)
}

/// Parses [`format_date`]'s text to seconds since the epoch.
pub(super) fn parse_date(text: &str) -> Option<i64> {
    let mut parts = text.trim().split(' ');
    let (date, time, zone) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let num = |s: &str| s.parse::<i64>().ok();
    let ymd: Vec<i64> = date.split('-').map(num).collect::<Option<_>>()?;
    let hms: Vec<i64> = time.split(':').map(num).collect::<Option<_>>()?;
    let [y, mo, d] = ymd[..] else { return None };
    let [h, mi, s] = hms[..] else { return None };
    // Years past what seconds since the epoch can hold in an `i64` are
    // refused (Java's dates reach ±292 million years).
    if !(1..=12).contains(&mo)
        || !(1..=31).contains(&d)
        || !(-292_000_000..=292_000_000).contains(&y)
        || !(0..=23).contains(&h)
        || !(0..=59).contains(&mi)
        || !(0..=60).contains(&s)
    {
        return None;
    }
    let (sign, digits) = match zone.split_at_checked(1)? {
        ("+", d) => (1, d),
        ("-", d) => (-1, d),
        _ => return None,
    };
    if digits.len() != 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let offset = sign * (num(&digits[..2])? * 3600 + num(&digits[2..])? * 60);
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + s - offset)
}

/// Days since 1970-01-01 of a proleptic Gregorian date (the inverse of
/// `civil`).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server with its whitelist off (Java 26.4's default is on).
    fn config() -> Config {
        Config { white_list: false, ..Config::new(PathBuf::from(".")) }
    }

    /// The four files as Java 26.4 writes them (Gson pretty printing; the
    /// UUIDs are Java's offline ones for the names).
    const OPS: &str = "[\n  {\n    \"uuid\": \"b50ad385-829d-3141-a216-7e7d7539ba7f\",\n    \"name\": \"Notch\",\n    \"level\": 4,\n    \"bypassesPlayerLimit\": false\n  }\n]";
    const WHITELIST: &str =
        "[\n  {\n    \"uuid\": \"b50ad385-829d-3141-a216-7e7d7539ba7f\",\n    \"name\": \"Notch\"\n  }\n]";
    const BANS: &str = "[\n  {\n    \"uuid\": \"b50ad385-829d-3141-a216-7e7d7539ba7f\",\n    \"name\": \"Notch\",\n    \"created\": \"2026-12-11 08:40:22 +0000\",\n    \"source\": \"Server\",\n    \"expires\": \"forever\",\n    \"reason\": \"Banned by an operator.\"\n  }\n]";
    const IP_BANS: &str = "[\n  {\n    \"ip\": \"192.168.0.7\",\n    \"created\": \"2026-12-11 08:40:22 +0000\",\n    \"source\": \"Alex\",\n    \"expires\": \"forever\"\n  }\n]";

    fn round_trip(kind: Kind, text: &str) -> StoredList {
        let mut list = StoredList::new(kind);
        list.read(text).unwrap();
        list
    }

    #[test]
    fn offline_uuids_are_javas() {
        // `UUID.nameUUIDFromBytes("OfflinePlayer:Notch")`.
        assert_eq!(Entry::player("Notch").key, "b50ad385-829d-3141-a216-7e7d7539ba7f");
    }

    /// Each file reads and writes back byte for byte in Java's layout
    /// (dates written in UTC here, as the fixtures are).
    #[test]
    fn javas_files_round_trip() {
        let ops = round_trip(Kind::Ops, OPS);
        assert_eq!(ops.entries[0].level, 4);
        assert_eq!(ops.entries[0].name, "Notch");
        assert_eq!(ops.to_json(), OPS);
        assert_eq!(round_trip(Kind::Whitelist, WHITELIST).to_json(), WHITELIST);
        let bans = round_trip(Kind::Bans, BANS);
        let ban = bans.entries[0].ban.clone().unwrap();
        assert_eq!((ban.source.as_str(), ban.expires, ban.reason_text()), ("Server", None, DEFAULT_BAN_REASON));
        assert_eq!(ban.created, parse_date("2026-12-11 08:40:22 +0000").unwrap());
        if local_offset() == 0 {
            assert_eq!(bans.to_json(), BANS);
            assert_eq!(round_trip(Kind::IpBans, IP_BANS).to_json(), IP_BANS);
        }
        let ips = round_trip(Kind::IpBans, IP_BANS);
        assert_eq!(ips.entries[0].key, "192.168.0.7");
        assert_eq!(ips.entries[0].ban.as_ref().unwrap().reason, None, "a missing reason stays missing");
        // Java writes IPv6 in full; it is keyed as admission spells it.
        let v6 = round_trip(Kind::IpBans, &IP_BANS.replace("192.168.0.7", "2001:db8:0:0:0:0:0:7"));
        assert_eq!(v6.entries[0].key, "2001:db8::7");
        // An empty list, and `null`, are `[]`.
        assert_eq!(StoredList::new(Kind::Ops).to_json(), "[]");
        assert!(round_trip(Kind::Ops, "null").entries.is_empty());
    }

    /// `StoredUserList.load`: entries without a name, or with a UUID that
    /// doesn't parse, are skipped; a missing level is 0; a file that isn't
    /// a list of objects fails.
    #[test]
    fn bad_entries_are_skipped_and_bad_files_fail() {
        let list = round_trip(
            Kind::Ops,
            r#"[{"uuid": "nope", "name": "A"}, {"uuid": "b50ad385-829d-3141-a216-7e7d7539ba7f"}, {"uuid": "B50AD385-829D-3141-A216-7E7D7539BA7F", "name": "Notch"}]"#,
        );
        assert_eq!(list.entries.len(), 1);
        assert_eq!(list.entries[0].level, 0);
        assert_eq!(list.entries[0].key, "b50ad385-829d-3141-a216-7e7d7539ba7f");
        for bad in ["{", "{}", "[1]", "[\"x\"]"] {
            assert!(StoredList::new(Kind::Bans).read(bad).is_err(), "{bad}");
        }
    }

    /// Missing files are created empty; a bad file is logged, left as it
    /// is and read as empty.
    #[test]
    fn missing_files_are_created_and_bad_ones_kept() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-servers")
            .join(format!("lists-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ops.json"), "not json").unwrap();
        let mut lists = Lists::load(&dir);
        assert!(lists.ops.entries.is_empty());
        assert_eq!(std::fs::read_to_string(dir.join("ops.json")).unwrap(), "not json");
        for file in ["whitelist.json", "banned-players.json", "banned-ips.json"] {
            assert_eq!(std::fs::read_to_string(dir.join(file)).unwrap(), "[]", "{file}");
        }
        // A change saves the list.
        let mut op = Entry::player("Alex");
        op.level = 4;
        assert!(lists.ops.add(op.clone()));
        assert!(!lists.ops.add(op), "the same entry again changes nothing");
        let again = Lists::load(&dir);
        assert_eq!(again.op_level("Alex"), Some(4));
        assert!(lists.ops.remove(&offline_uuid("Alex")));
        assert!(!lists.ops.remove(&offline_uuid("Alex")));
        assert_eq!(std::fs::read_to_string(dir.join("ops.json")).unwrap(), "[]");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `canPlayerLogin`'s order and texts.
    #[test]
    fn admission_follows_javas_order_and_messages() {
        let mut lists = Lists::default();
        let mut config = config();
        let ip: IpAddr = "10.0.0.5".parse().unwrap();
        assert_eq!(lists.can_login("Steve", Some(ip), 0, &config), Ok(()));
        // Full at `max-players` (20) players.
        assert_eq!(lists.can_login("Steve", Some(ip), 20, &config), Err(Refusal::Full));
        assert_eq!(Refusal::Full.text(), "The server is full!");
        // IP banned, with the default reason.
        lists.ip_bans.add(Entry::ip("10.0.0.5", Ban::new(0, "Server", None)));
        let refused = lists.can_login("Steve", Some(ip), 20, &config).unwrap_err();
        assert_eq!(refused.text(), "Your IP address is banned from this server.\nReason: Banned by an operator.");
        // Not whitelisted comes before the IP ban.
        config.white_list = true;
        assert_eq!(lists.can_login("Steve", Some(ip), 20, &config), Err(Refusal::NotWhitelisted));
        assert_eq!(Refusal::NotWhitelisted.text(), "You are not white-listed on this server!");
        // Banned comes first, with its reason and expiry.
        let mut ban = Ban::new(0, "Alex", Some("Griefing".into()));
        ban.expires = Some(now_secs() + 3600);
        let mut entry = Entry::player("Steve");
        entry.ban = Some(ban);
        lists.bans.add(entry);
        let text = lists.can_login("Steve", Some(ip), 20, &config).unwrap_err().text();
        assert!(text.starts_with("You are banned from this server.\nReason: Griefing\nYour ban will be removed on "));
        // An expired ban is gone (`removeExpired`).
        lists.bans.entries[0].ban.as_mut().unwrap().expires = Some(now_secs() - 1);
        assert_eq!(lists.can_login("Steve", Some(ip), 20, &config), Err(Refusal::NotWhitelisted));
        assert!(lists.bans.entries.is_empty());
        // An operator is whitelisted, and one who bypasses the limit joins
        // a full server.
        config.white_list = true;
        lists.ip_bans.entries.clear();
        let mut op = Entry::player("Alex");
        op.level = 4;
        lists.ops.add(op.clone());
        assert_eq!(lists.can_login("Alex", Some(ip), 3, &config), Ok(()));
        assert_eq!(lists.can_login("Alex", Some(ip), 20, &config), Err(Refusal::Full));
        op.bypasses_player_limit = true;
        lists.ops.add(op);
        assert_eq!(lists.can_login("Alex", Some(ip), 20, &config), Ok(()));
        lists.whitelist.add(Entry::player("Steve"));
        assert_eq!(lists.can_login("Steve", Some(ip), 0, &config), Ok(()));
    }

    /// `isUnderSpawnProtection`: a square of the radius round the spawn,
    /// for non-operators in the spawn's level while anyone is an operator.
    #[test]
    fn spawn_protection_needs_an_operator_and_spares_operators() {
        let spawn = IVec3::new(100, 64, -20);
        let at = |x, z| IVec3::new(x, 5, z);
        assert!(under_spawn_protection(at(116, -36), spawn, 16, true, true, false));
        assert!(!under_spawn_protection(at(117, -20), spawn, 16, true, true, false));
        assert!(!under_spawn_protection(at(100, -20), spawn, 16, true, false, false), "no operators: off");
        assert!(!under_spawn_protection(at(100, -20), spawn, 16, true, true, true), "operators build");
        assert!(!under_spawn_protection(at(100, -20), spawn, 0, true, true, false), "radius 0: off");
        assert!(!under_spawn_protection(at(100, -20), spawn, 16, false, true, false), "another level");
    }

    #[test]
    fn idle_timeout_is_in_whole_minutes_and_zero_is_off() {
        assert!(!idle_too_long(Duration::from_secs(600), 0));
        assert!(!idle_too_long(Duration::from_secs(60), 1));
        assert!(idle_too_long(Duration::from_millis(60_001), 1));
    }

    #[test]
    fn ban_dates_are_javas_format() {
        let t = parse_date("2026-12-11 08:40:22 +0000").unwrap();
        assert_eq!(format_date(t, 0), "2026-12-11 08:40:22 +0000");
        assert_eq!(format_date(t, 3600 + 1800), "2026-12-11 10:10:22 +0130");
        assert_eq!(parse_date("2026-12-11 10:10:22 +0130"), Some(t));
        assert_eq!(format_date(t, -5 * 3600), "2026-12-11 03:40:22 -0500");
        assert_eq!(format_expiry(t, 0), "2026-12-11 at 08:40:22 UTC");
        assert_eq!(parse_date("forever"), None);
        assert_eq!(parse_date("1970-01-01 00:00:00 +0000"), Some(0));
        // Malformed zones and years past an `i64` of seconds are refused.
        assert_eq!(parse_date("2026-12-11 08:40:22 +0\u{e9}1"), None);
        assert_eq!(parse_date("1000000000000-01-01 00:00:00 +0000"), None);
        assert_eq!(parse_date(&format!("{}-01-01 00:00:00 +0000", i64::MAX)), None);
        // Gson's HTML-safe escapes.
        assert_eq!(gson_string("a<b>&'c'=\"d\""), "\"a\\u003cb\\u003e\\u0026\\u0027c\\u0027\\u003d\\\"d\\\"\"");
    }
}
