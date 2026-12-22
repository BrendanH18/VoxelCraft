//! v1.11 Track 1: a dedicated server's `server.properties`
//! ([verification record](../../docs/verification/2026-12-11-v1.11-track-1-config-lifecycle.md)).
//!
//! Java 26.4 reads the file with `java.util.Properties` (`Settings
//! .loadFromFile`), reads each key it knows with its default
//! (`DedicatedServerProperties`), puts the value it ended with back, and
//! writes the whole file at every start (`Main`: `settings.forceSave()`):
//! a missing file is written with every default, a missing key is added, a
//! bad value is replaced by the default (silently: Java's parsers return
//! `null` and `Settings.get` takes the default), and keys it doesn't know
//! are kept. Keys whose behaviour VoxelCraft lacks are read and written the
//! same way and otherwise ignored; the record lists them.

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::net::{SocketAddr, ToSocketAddrs};
use std::path::{Path, PathBuf};

use super::server::Config;
use crate::simulation::difficulty::Difficulty;
use voxelcraft::rules::GameMode;

/// The file, in the server's folder.
pub(super) const FILE: &str = "server.properties";

/// The comment `Settings.store` passes to `Properties.store`.
const HEADER: &str = "Minecraft server properties";

/// Create the replacement privately, even before we write the first byte.
/// A left-over link must never redirect the write to another file.
fn create_replacement(original: &Path, tmp: &Path) -> io::Result<std::fs::File> {
    let source = std::fs::OpenOptions::new().write(true).open(original)?;
    match std::fs::remove_file(tmp) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    #[cfg(windows)]
    {
        drop(source);
        windows::create_with_dacl(original, tmp)
    }
    #[cfg(not(windows))]
    {
        let mut options = std::fs::OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.write(true).create_new(true).open(tmp)?;
        if let Err(e) = copy_access(&source, &file) {
            let _ = std::fs::remove_file(tmp);
            return Err(e);
        }
        Ok(file)
    }
}

#[cfg(not(windows))]
fn copy_access(source: &std::fs::File, file: &std::fs::File) -> io::Result<()> {
    let original = source.metadata()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::{MetadataExt, fchown};
        // Restore the identities before granting any group or other access.
        let new = file.metadata()?;
        if (original.uid(), original.gid()) != (new.uid(), new.gid()) {
            fchown(file, Some(original.uid()), Some(original.gid()))?;
        }
    }
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{XattrFlags, fgetxattr, fgetxattr_query, fremovexattr, fsetxattr};
        use rustix::io::Errno;
        const ACL: &str = "system.posix_acl_access";
        // A directory default may grant named users access when chmod
        // widens the ACL mask. Replace or remove it before setting the mode.
        match fgetxattr_query(source, ACL) {
            Ok(size) => {
                let mut acl = vec![0; size];
                let n = fgetxattr(source, ACL, &mut acl[..])?;
                fsetxattr(file, ACL, &acl[..n], XattrFlags::empty())?;
            }
            Err(Errno::NODATA) => match fremovexattr(file, ACL) {
                Ok(()) | Err(Errno::NODATA) => {}
                Err(e) => return Err(e.into()),
            },
            Err(Errno::NOTSUP) => {} // The filesystem has no POSIX ACLs.
            Err(e) => return Err(e.into()),
        }
    }
    file.set_permissions(original.permissions())
}

#[cfg(windows)]
mod windows {
    use std::ffi::c_void;
    use std::fs::File;
    use std::os::windows::{ffi::OsStrExt, io::FromRawHandle};
    use std::ptr::null_mut;

    use super::*;

    #[repr(C)]
    struct SecurityAttributes {
        length: u32,
        descriptor: *mut c_void,
        inherit_handle: i32,
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn GetFileSecurityW(path: *const u16, info: u32, descriptor: *mut c_void, size: u32, needed: *mut u32) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateFileW(
            path: *const u16,
            access: u32,
            share: u32,
            security: *const SecurityAttributes,
            disposition: u32,
            flags: u32,
            template: *mut c_void,
        ) -> *mut c_void;
    }

    /// Windows Permissions only tracks the read-only bit. Give CreateFileW
    /// the original access list, including its inheritance protection.
    pub(super) fn create_with_dacl(original: &Path, tmp: &Path) -> io::Result<File> {
        const DACL_SECURITY_INFORMATION: u32 = 4;
        const GENERIC_WRITE: u32 = 0x4000_0000;
        const CREATE_NEW: u32 = 1;
        const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;
        let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        let original = wide(original);
        let tmp = wide(tmp);
        let mut needed = 0;
        // SAFETY: both paths are NUL-terminated. The size query takes a null
        // buffer. The DWORD-aligned, self-relative descriptor stays alive
        // through CreateFileW, which copies it and returns an owned handle.
        unsafe {
            GetFileSecurityW(original.as_ptr(), DACL_SECURITY_INFORMATION, null_mut(), 0, &mut needed);
            if needed == 0 {
                return Err(io::Error::last_os_error());
            }
            let mut buffer = vec![0u32; (needed as usize).div_ceil(4)];
            let descriptor = buffer.as_mut_ptr().cast();
            if GetFileSecurityW(original.as_ptr(), DACL_SECURITY_INFORMATION, descriptor, needed, &mut needed) == 0 {
                return Err(io::Error::last_os_error());
            }
            let security =
                SecurityAttributes { length: size_of::<SecurityAttributes>() as u32, descriptor, inherit_handle: 0 };
            let handle =
                CreateFileW(tmp.as_ptr(), GENERIC_WRITE, 0, &security, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, null_mut());
            if handle as isize == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(File::from_raw_handle(handle))
        }
    }
}

/// A properties file's keys and values (`java.util.Properties`), written
/// sorted by key as Java 18 and later's `Properties.store` does.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Properties {
    pub entries: BTreeMap<String, String>,
}

impl Properties {
    /// `Properties.load`: natural lines (`\n`, `\r` or `\r\n`), leading
    /// white space skipped, `#` and `!` comments, a line ending in an odd
    /// number of backslashes continued on the next, the key ending at the
    /// first unescaped `=`, `:` or white space, and `\t`, `\n`, `\r`, `\f`,
    /// `\uXXXX` and `\x` escapes. A later key replaces an earlier one.
    pub fn parse(text: &str) -> Self {
        let mut entries = BTreeMap::new();
        let mut logical = String::new();
        let mut continuing = false;
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut lines = text.split('\n').peekable();
        while let Some(line) = lines.next() {
            let line = line.trim_start_matches([' ', '\t', '\x0c']);
            if !continuing && (line.is_empty() || line.starts_with('#') || line.starts_with('!')) {
                continue;
            }
            let slashes = line.chars().rev().take_while(|&c| c == '\\').count();
            if slashes % 2 == 1 {
                logical.push_str(&line[..line.len() - 1]);
                continuing = true;
                if lines.peek().is_some() {
                    continue;
                }
            } else {
                logical.push_str(line);
                continuing = false;
            }
            let (key, value) = split_entry(&logical);
            entries.insert(unescape(key), unescape(value));
            logical.clear();
        }
        Self { entries }
    }

    /// Reads `path` as UTF-8, or as ISO 8859-1 when it isn't
    /// (`Settings.loadFromFile`). Never replace an unreadable file with
    /// just the key a command wanted to change.
    fn read(path: &Path) -> io::Result<Self> {
        let bytes = std::fs::read(path)?;
        let text = String::from_utf8(bytes).unwrap_or_else(|e| {
            log::info!("Failed to load properties as UTF-8 from file {}, trying ISO_8859_1", path.display());
            e.into_bytes().into_iter().map(char::from).collect()
        });
        Ok(Self::parse(&text))
    }

    /// `Properties.store(Writer, comments)`: the comment, the date as
    /// `Date.toString` gives it, then every entry sorted by key, each line
    /// ended by the system's line separator.
    pub fn store(&self, date: &str) -> String {
        let eol = if cfg!(windows) { "\r\n" } else { "\n" };
        let mut out = format!("#{HEADER}{eol}#{date}{eol}");
        for (key, value) in &self.entries {
            out.push_str(&escape(key, true));
            out.push('=');
            out.push_str(&escape(value, false));
            out.push_str(eol);
        }
        out
    }

    /// Write beside the existing file and replace it only after the whole
    /// write succeeds, keeping its permissions (it can contain secrets).
    fn save(&self, path: &Path) -> io::Result<()> {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let text = self.store(&java_date(now as i64));
        let path = match path.canonicalize() {
            Ok(path) => path,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return std::fs::write(path, text),
            Err(e) => return Err(e),
        };
        let tmp = path.with_added_extension("tmp");
        let mut file = create_replacement(&path, &tmp)?;
        let written = file.write_all(text.as_bytes());
        drop(file);
        let result = written.and_then(|()| std::fs::rename(&tmp, path));
        if result.is_err() {
            let _ = std::fs::remove_file(tmp);
        }
        result
    }

    /// `Settings.get`: the value read with `parse`, or `default` when the
    /// key is missing or `parse` refuses it; the value ended with is put
    /// back as `show` writes it.
    fn get<V>(&mut self, key: &str, parse: impl Fn(&str) -> Option<V>, show: impl Fn(&V) -> String, default: V) -> V {
        let value = self.entries.get(key).and_then(|v| parse(v)).unwrap_or(default);
        self.entries.insert(key.to_string(), show(&value));
        value
    }

    /// An `int` key (`Integer.parseInt`; a bad number is the default).
    fn int(&mut self, key: &str, default: i32) -> i32 {
        self.get(key, |v| v.parse().ok(), i32::to_string, default)
    }

    /// A `long` key.
    fn long(&mut self, key: &str, default: i64) -> i64 {
        self.get(key, |v| v.parse().ok(), i64::to_string, default)
    }

    /// A `boolean` key: `Boolean.valueOf`, so anything but `true` (in any
    /// case) is false, never the default.
    fn bool(&mut self, key: &str, default: bool) -> bool {
        self.get(key, |v| Some(v.eq_ignore_ascii_case("true")), bool::to_string, default)
    }

    /// A `String` key, kept as written.
    fn string(&mut self, key: &str, default: &str) -> String {
        self.get(key, |v| Some(v.to_string()), String::clone, default.to_string())
    }

    /// `Settings.getLegacy`: a key Java reads once and removes.
    fn legacy(&mut self, key: &str) -> Option<String> {
        self.entries.remove(key)
    }
}

/// The key and the (still escaped) value of a logical line
/// (`Properties.load0`).
fn split_entry(line: &str) -> (&str, &str) {
    let mut escaped = false;
    let mut key_end = line.len();
    let mut value_start = line.len();
    let mut separator = false;
    for (i, c) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '=' | ':' => {
                key_end = i;
                value_start = i + 1;
                separator = true;
                break;
            }
            ' ' | '\t' | '\x0c' => {
                key_end = i;
                value_start = i + 1;
                break;
            }
            _ => {}
        }
    }
    let mut rest = line[value_start..].trim_start_matches([' ', '\t', '\x0c']);
    if !separator && let Some(after) = rest.strip_prefix(['=', ':']) {
        rest = after.trim_start_matches([' ', '\t', '\x0c']);
    }
    (&line[..key_end], rest)
}

/// `Properties.loadConvert`.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('f') => out.push('\x0c'),
            Some('u') => {
                let unit = |chars: &std::str::Chars| {
                    let hex: String = chars.clone().take(4).collect();
                    u32::from_str_radix(&hex, 16).ok().filter(|_| hex.len() == 4)
                };
                let first = unit(&chars);
                // Java's `char`s are UTF-16: a high surrogate followed by
                // `\u` and a low one is one character.
                let pair = first.filter(|u| (0xD800..0xDC00).contains(u)).and_then(|high| {
                    let mut rest = chars.clone();
                    rest.nth(3);
                    (rest.next() == Some('\\') && rest.next() == Some('u'))
                        .then(|| unit(&rest))
                        .flatten()
                        .filter(|low| (0xDC00..0xE000).contains(low))
                        .and_then(|low| char::from_u32(0x10000 + ((high - 0xD800) << 10) + (low - 0xDC00)))
                });
                match (pair, first.and_then(char::from_u32)) {
                    (Some(decoded), _) => {
                        out.push(decoded);
                        chars.nth(9);
                    }
                    (None, Some(decoded)) => {
                        out.push(decoded);
                        chars.nth(3);
                    }
                    (None, None) => out.push('u'),
                }
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

/// `Properties.saveConvert` without Unicode escapes (the `Writer` form):
/// a key's spaces are escaped, a value's only when leading.
fn escape(text: &str, key: bool) -> String {
    let mut out = String::with_capacity(text.len());
    for (i, c) in text.chars().enumerate() {
        match c {
            ' ' if i == 0 || key => out.push_str("\\ "),
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\x0c' => out.push_str("\\f"),
            '=' | ':' | '#' | '!' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// `Date.toString` for `secs` since the epoch, in UTC:
/// `Fri Dec 11 08:40:55 UTC 2026`.
pub(super) fn java_date(secs: i64) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let days = secs.div_euclid(86_400);
    let (year, month, day) = crate::update::backup::civil(days);
    let t = secs.rem_euclid(86_400);
    format!(
        "{} {} {day:02} {:02}:{:02}:{:02} UTC {year}",
        DAYS[days.rem_euclid(7) as usize],
        MONTHS[(month - 1) as usize],
        t / 3600,
        t / 60 % 60,
        t % 60
    )
}

/// `SecurityConfig.generateSecretKey`: 40 random letters and digits, for
/// `management-server-secret` (written, never used: VoxelCraft has no
/// management server).
fn secret() -> String {
    use std::hash::{BuildHasher, Hasher};
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let state = std::collections::hash_map::RandomState::new();
    (0..40u64)
        .map(|i| {
            let mut h = state.build_hasher();
            h.write_u64(i);
            ALPHABET[(h.finish() % ALPHABET.len() as u64) as usize] as char
        })
        .collect()
}

/// `dispatchNumberOrString(GameType::byId, GameType::byName)`: an id (out
/// of range: survival) or a name (unknown: survival).
fn game_mode(value: &str) -> Option<GameMode> {
    Some(match value.parse::<i32>() {
        Ok(id) => usize::try_from(id).ok().and_then(|i| GameMode::ALL.get(i)).copied().unwrap_or(GameMode::Survival),
        // `StringRepresentable.EnumCodec.byName`: the exact name.
        Err(_) => GameMode::ALL.into_iter().find(|m| m.name() == value).unwrap_or(GameMode::Survival),
    })
}

/// `dispatchNumberOrString(Difficulty::byId, Difficulty::byName)`: an id
/// wraps round the four; an unknown name is no value (the default).
fn difficulty(value: &str) -> Option<Difficulty> {
    match value.parse::<i32>() {
        Ok(id) => Some(Difficulty::ALL[id.rem_euclid(4) as usize]),
        Err(_) => Difficulty::ALL.into_iter().find(|d| d.name() == value),
    }
}

/// `deserializePermission`: an `int`, clamped to 0–4
/// (`PermissionLevel.byId`, `OutOfBoundsStrategy.CLAMP`).
fn permission(value: &str) -> Option<u8> {
    value.parse::<i32>().ok().map(|level| level.clamp(0, 4) as u8)
}

impl Config {
    /// Reads `server.properties` in `dir` into a configuration, then writes
    /// the file back with every key (Java's `forceSave` at every start).
    /// The error is why the server can't start.
    pub fn load(dir: PathBuf) -> Result<Self, String> {
        let path = dir.join(FILE);
        let mut props = match Properties::read(&path) {
            Ok(props) => props,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Properties::default(),
            Err(e) => return Err(format!("Failed to load properties from file: {} ({e})", path.display())),
        };
        let config = Self::from_properties(dir, &mut props)?;
        if let Err(e) = props.save(&path) {
            log::error!("Failed to store properties to file: {} ({e})", path.display());
        }
        Ok(config)
    }

    /// v1.11 integration: `DedicatedServerSettings.update` for one key a
    /// command changed. Re-read the file to preserve unrelated changes.
    pub(super) fn store_key(&self, key: &str, value: impl ToString) -> bool {
        let path = self.dir.join(FILE);
        let result = Properties::read(&path).and_then(|mut props| {
            props.entries.insert(key.into(), value.to_string());
            props.save(&path)
        });
        if let Err(e) = result {
            log::error!("Failed to update {key} in {} ({e})", path.display());
            return false;
        }
        true
    }

    /// `DedicatedServerProperties`: every Java 26.4 key, read in its order
    /// with its default, and left in `props` as it will be written.
    pub(super) fn from_properties(dir: PathBuf, props: &mut Properties) -> Result<Self, String> {
        let mut config = Self::new(dir);
        // VoxelCraft has no accounts: a server never authenticates.
        props.entries.insert("online-mode".into(), "false".into());
        props.bool("prevent-proxy-connections", false);
        let server_ip = props.string("server-ip", "");
        config.allow_flight = props.bool("allow-flight", false);
        config.motd = props.string("motd", "A Minecraft Server");
        props.string("status-contact-details", "");
        props.bool("enable-code-of-conduct", false);
        props.string("bug-report-link", "");
        config.force_gamemode = props.bool("force-gamemode", false);
        config.enforce_whitelist = props.bool("enforce-whitelist", false);
        config.difficulty = props.get("difficulty", difficulty, |d| d.name().to_string(), Difficulty::Easy);
        config.game_mode = props.get("gamemode", game_mode, |m| m.name().to_string(), GameMode::Survival);
        config.level_name = props.string("level-name", "world");
        let port = props.get("server-port", |v| v.parse::<u16>().ok(), u16::to_string, super::server::DEFAULT_PORT);
        props.bool("management-server-enabled", false);
        props.string("management-server-host", "localhost");
        props.int("management-server-port", 0);
        if !props.entries.contains_key("management-server-secret") {
            props.entries.insert("management-server-secret".into(), secret());
        }
        props.bool("management-server-tls-enabled", true);
        props.string("management-server-tls-keystore", "");
        props.string("management-server-tls-keystore-password", "");
        props.string("management-server-allowed-origins", "");
        props.legacy("announce-player-achievements");
        props.bool("enable-query", false);
        props.int("query.port", 25565);
        props.bool("enable-rcon", false);
        props.int("rcon.port", 25575);
        props.string("rcon.password", "");
        config.hardcore = props.bool("hardcore", false);
        props.bool("use-native-transport", true);
        config.spawn_protection = props.int("spawn-protection", 16).max(0) as u32;
        config.op_permission_level = props.get("op-permission-level", permission, u8::to_string, 4);
        config.function_permission_level = props.get("function-permission-level", permission, u8::to_string, 2);
        props.long("max-tick-time", 60_000);
        props.int("max-chained-neighbor-updates", 1_000_000);
        props.int("rate-limit", 0);
        props.int("command-spam-threshold-seconds", 10);
        props.int("chat-spam-threshold-seconds", 10);
        config.view_distance = props.int("view-distance", 10);
        config.simulation_distance = props.int("simulation-distance", 10);
        config.max_players = props.int("max-players", 20).max(0) as u32;
        props.int("network-compression-threshold", 256);
        props.bool("broadcast-rcon-to-ops", true);
        props.bool("broadcast-console-to-ops", true);
        props.get(
            "max-world-size",
            |v| v.parse::<i32>().ok().map(|s| s.clamp(1, 29_999_984)),
            i32::to_string,
            29_999_984,
        );
        props.bool("sync-chunk-writes", true);
        props.string("region-file-compression", "deflate");
        props.bool("enable-jmx-monitoring", false);
        config.enable_status = props.bool("enable-status", true);
        props.bool("enable-legacy-status", true);
        config.hide_online_players = props.bool("hide-online-players", false);
        props.get(
            "entity-broadcast-range-percentage",
            |v| v.parse::<i32>().ok().map(|p| p.clamp(10, 1000)),
            i32::to_string,
            100,
        );
        props.string("text-filtering-config", "");
        props.int("text-filtering-version", 0);
        config.player_idle_timeout = props.int("player-idle-timeout", 0).max(0) as u32;
        props.int("status-heartbeat-interval", 0);
        config.white_list = props.bool("white-list", true);
        props.bool("enforce-secure-profile", true);
        config.log_ips = props.bool("log-ips", true);
        config.pause_when_empty_seconds = props.int("pause-when-empty-seconds", 60).max(0) as u32;
        props.string("allowed-connection-ids", "");
        props.int("key-rotation-period-seconds", 60);
        props.bool("accepts-transfers", false);
        // The constructor's keys.
        let seed = props.string("level-seed", "");
        config.seed = super::title::worlds::parse_seed(&seed);
        config.generate_structures = props.bool("generate-structures", true);
        config.generator_settings =
            super::world_options::generator_settings(&props.string("generator-settings", "{}"))?;
        props.entries.insert("generator-settings".into(), config.generator_settings.to_string());
        config.level_type =
            props.get("level-type", |v| Some(v.to_lowercase()), String::clone, "minecraft:normal".to_string());
        props.string("resource-pack-id", "");
        props.string("resource-pack", "");
        props.string("resource-pack-sha1", "");
        props.legacy("resource-pack-hash");
        props.bool("require-resource-pack", false);
        props.string("resource-pack-prompt", "");
        props.string("initial-enabled-packs", "vanilla");
        props.string("initial-disabled-packs", "");
        config.address = if server_ip.is_empty() {
            SocketAddr::from((std::net::Ipv4Addr::UNSPECIFIED, port))
        } else {
            (server_ip.as_str(), port)
                .to_socket_addrs()
                .ok()
                .and_then(|mut a| a.next())
                .ok_or_else(|| format!("Unknown server-ip {server_ip:?}"))?
        };
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(any(windows, unix))]
    #[test]
    fn a_replacement_keeps_the_properties_file_private() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-servers")
            .join(format!("properties-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE);
        std::fs::write(&path, "difficulty=easy\n").unwrap();
        #[cfg(windows)]
        let permissions = {
            use std::process::Command;
            // Convert inherited grants into explicit ones. A fresh file
            // inheriting from this directory would show different ACEs.
            assert!(Command::new("icacls").arg(&path).arg("/inheritance:d").status().unwrap().success());
            || {
                let result = Command::new("icacls").arg(&path).output().unwrap();
                assert!(result.status.success());
                result.stdout
            }
        };
        #[cfg(unix)]
        let permissions = {
            use std::os::unix::fs::{MetadataExt, PermissionsExt};
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
            || {
                let meta = std::fs::metadata(&path).unwrap();
                (meta.uid(), meta.gid(), meta.mode())
            }
        };
        let before = permissions();
        Properties::parse("difficulty=hard").save(&path).unwrap();
        assert_eq!(permissions(), before);
        assert_eq!(Properties::read(&path).unwrap().entries["difficulty"], "hard");
        #[cfg(target_os = "linux")]
        {
            use rustix::fs::{XattrFlags, getxattr, setxattr};
            // Linux's POSIX ACL encoding of chmod 640 followed by
            // setfacl -m u:65534:---. No external tools needed on CI.
            const ACL: &str = "system.posix_acl_access";
            let mut acl = 2u32.to_le_bytes().to_vec();
            let any = u32::MAX;
            for (tag, perm, id) in [(1u16, 6u16, any), (2, 0, 65534), (4, 4, any), (16, 4, any), (32, 0, any)] {
                acl.extend(tag.to_le_bytes());
                acl.extend(perm.to_le_bytes());
                acl.extend(id.to_le_bytes());
            }
            match setxattr(&path, ACL, &acl, XattrFlags::empty()) {
                Ok(()) => {
                    Properties::parse("difficulty=normal").save(&path).unwrap();
                    let mut saved = vec![0; acl.len()];
                    assert_eq!(getxattr(&path, ACL, &mut saved[..]).unwrap(), acl.len());
                    assert_eq!(saved, acl);
                }
                Err(rustix::io::Errno::NOTSUP) => {}
                Err(e) => panic!("could not set the test ACL: {e}"),
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// What Java 26.4's server writes on its first start
    /// (`java -jar server.jar --initSettings`, 2026-12-11), with VoxelCraft's
    /// `online-mode` and the secret left out (it is random).
    const JAVA_DEFAULTS: &str = "\
#Minecraft server properties
#Fri Dec 11 08:40:55 UTC 2026
accepts-transfers=false
allow-flight=false
allowed-connection-ids=
broadcast-console-to-ops=true
broadcast-rcon-to-ops=true
bug-report-link=
chat-spam-threshold-seconds=10
command-spam-threshold-seconds=10
difficulty=easy
enable-code-of-conduct=false
enable-jmx-monitoring=false
enable-legacy-status=true
enable-query=false
enable-rcon=false
enable-status=true
enforce-secure-profile=true
enforce-whitelist=false
entity-broadcast-range-percentage=100
force-gamemode=false
function-permission-level=2
gamemode=survival
generate-structures=true
generator-settings={}
hardcore=false
hide-online-players=false
initial-disabled-packs=
initial-enabled-packs=vanilla
key-rotation-period-seconds=60
level-name=world
level-seed=
level-type=minecraft\\:normal
log-ips=true
management-server-allowed-origins=
management-server-enabled=false
management-server-host=localhost
management-server-port=0
management-server-secret=SECRET
management-server-tls-enabled=true
management-server-tls-keystore=
management-server-tls-keystore-password=
max-chained-neighbor-updates=1000000
max-players=20
max-tick-time=60000
max-world-size=29999984
motd=A Minecraft Server
network-compression-threshold=256
online-mode=false
op-permission-level=4
pause-when-empty-seconds=60
player-idle-timeout=0
prevent-proxy-connections=false
query.port=25565
rate-limit=0
rcon.password=
rcon.port=25575
region-file-compression=deflate
require-resource-pack=false
resource-pack=
resource-pack-id=
resource-pack-prompt=
resource-pack-sha1=
server-ip=
server-port=25565
simulation-distance=10
spawn-protection=16
status-contact-details=
status-heartbeat-interval=0
sync-chunk-writes=true
text-filtering-config=
text-filtering-version=0
use-native-transport=true
view-distance=10
white-list=true
";

    fn written(text: &str) -> (Config, String) {
        let mut props = Properties::parse(text);
        let config = Config::from_properties(PathBuf::from("srv"), &mut props).unwrap();
        let mut file = props.store("Fri Dec 11 08:40:55 UTC 2026");
        if cfg!(windows) {
            file = file.replace("\r\n", "\n");
        }
        (config, file)
    }

    /// A missing file is written as Java 26.4 writes its first one, key for
    /// key, with `online-mode=false`.
    #[test]
    fn a_new_file_has_javas_defaults() {
        let (config, file) = written("");
        let secret = file.lines().find_map(|l| l.strip_prefix("management-server-secret=")).unwrap();
        assert!(
            secret.len() == 40 && secret.bytes().all(|b| b.is_ascii_alphanumeric()),
            "a secret of {} bytes",
            secret.len()
        );
        assert_eq!(file.replace(secret, "SECRET"), JAVA_DEFAULTS);
        assert_eq!(config.motd, "A Minecraft Server");
        assert_eq!((config.max_players, config.white_list, config.enforce_whitelist), (20, true, false));
        assert_eq!((config.op_permission_level, config.function_permission_level), (4, 2));
        assert_eq!((config.player_idle_timeout, config.spawn_protection), (0, 16));
        assert!(!config.allow_flight && !config.force_gamemode && config.log_ips);
        assert_eq!(config.address, "0.0.0.0:25565".parse().unwrap());
        assert_eq!((config.level_name.as_str(), config.seed), ("world", None));
        assert_eq!((config.level_type.as_str(), config.generate_structures), ("minecraft:normal", true));
        assert_eq!(config.generator_settings, serde_json::json!({}));
    }

    /// Java's own file reads back to the same file (its secret kept), and
    /// a second pass changes nothing.
    #[test]
    fn the_file_survives_a_round_trip() {
        let java = JAVA_DEFAULTS.replace("online-mode=false", "online-mode=true");
        let (_, file) = written(&java);
        assert_eq!(file, JAVA_DEFAULTS);
        assert_eq!(written(&file).1, file);
    }

    /// Unknown keys stay; the legacy keys Java reads once go; keys moved to
    /// game rules in 26.4 (`pvp`, `enable-command-block`) are unknown ones.
    #[test]
    fn unknown_keys_are_kept_and_legacy_ones_removed() {
        let (_, file) = written(
            "pvp=false\nenable-command-block=true\nmy-plugin.colour = red\nresource-pack-hash=abc\nannounce-player-achievements=true\n",
        );
        assert!(file.contains("\npvp=false\n") && file.contains("\nenable-command-block=true\n"));
        assert!(file.contains("\nmy-plugin.colour=red\n"));
        assert!(!file.contains("resource-pack-hash") && !file.contains("announce-player-achievements"));
    }

    /// Bad values fall back to the default and the default is written;
    /// ids and names both work where Java's `dispatchNumberOrString` reads
    /// them.
    #[test]
    fn bad_values_become_defaults() {
        let (config, file) = written(
            "max-players=lots\nview-distance= 12\nwhite-list=yes\ndifficulty=Hard\ngamemode=wizard\n\
             op-permission-level=9\nserver-port=99999\nmotd=Hi: there\\n#1\nlevel-type=FLAT\n",
        );
        assert_eq!(config.max_players, 20);
        assert!(file.contains("\nmax-players=20\n"));
        assert_eq!(config.view_distance, 12, "leading white space isn't part of the value");
        assert!(!config.white_list && file.contains("\nwhite-list=false\n"), "Boolean.valueOf");
        assert_eq!(config.difficulty, Difficulty::Easy, "names are exact");
        assert_eq!(config.game_mode, GameMode::Survival);
        assert_eq!(config.op_permission_level, 4);
        assert!(file.contains("\nop-permission-level=4\n"));
        assert_eq!(config.address.port(), 25565);
        assert_eq!(config.motd, "Hi: there\n#1");
        assert!(file.contains("\nmotd=Hi\\: there\\n\\#1\n"));
        assert!(file.contains("\nlevel-type=flat\n"));
        let (config, file) = written("difficulty=6\ngamemode=1\nop-permission-level=-3\n");
        assert_eq!(
            (config.difficulty, config.game_mode, config.op_permission_level),
            (Difficulty::Normal, GameMode::Creative, 0)
        );
        assert!(file.contains("\ndifficulty=normal\n") && file.contains("\ngamemode=creative\n"));
    }

    /// v1.14 Track 0: the kind of a new world. `generator-settings` is
    /// written back as compact JSON, an empty one as `{}`, and text that is
    /// no JSON object keeps the server from starting (`GsonHelper.parse`).
    #[test]
    fn the_kind_of_a_new_world() {
        let (config, file) = written(
            "level-type=minecraft\\:FLAT\ngenerate-structures=False\ngenerator-settings={ \"layers\"\\: [], \"lakes\"\\: true }\n",
        );
        assert_eq!((config.level_type.as_str(), config.generate_structures), ("minecraft:flat", false));
        assert_eq!(config.generator_settings, serde_json::json!({"lakes": true, "layers": []}));
        assert!(file.contains("\nlevel-type=minecraft\\:flat\n") && file.contains("\ngenerate-structures=false\n"));
        assert!(file.contains("\ngenerator-settings={\"lakes\"\\:true,\"layers\"\\:[]}\n"), "{file}");
        assert!(written("generator-settings=\n").1.contains("\ngenerator-settings={}\n"));
        for bad in ["generator-settings=3;minecraft\\:dirt\n", "generator-settings=[]\n"] {
            let e = Config::from_properties(PathBuf::from("srv"), &mut Properties::parse(bad)).unwrap_err();
            assert!(e.starts_with("generator-settings: "), "{e}");
        }
    }

    /// The keys VoxelCraft honours reach the configuration.
    #[test]
    fn a_configuration_from_properties() {
        let (config, _) = written(
            "motd=Our world\nserver-ip=127.0.0.1\nserver-port=25601\nmax-players=5\nlevel-name=survival_2\n\
             level-seed=1234\ngamemode=creative\nforce-gamemode=true\ndifficulty=hard\nhardcore=true\n\
             view-distance=6\nsimulation-distance=4\nspawn-protection=0\nplayer-idle-timeout=15\n\
             allow-flight=true\nwhite-list=false\nenforce-whitelist=true\nop-permission-level=3\n\
             function-permission-level=4\npause-when-empty-seconds=0\nlog-ips=false\n\
             enable-status=false\nhide-online-players=TRUE\n",
        );
        assert_eq!(config.motd, "Our world");
        assert!(!config.enable_status && config.hide_online_players);
        assert_eq!(config.address, "127.0.0.1:25601".parse().unwrap());
        assert_eq!((config.max_players, config.level_name.as_str(), config.seed), (5, "survival_2", Some(1234)));
        assert_eq!(
            (config.game_mode, config.difficulty, config.hardcore),
            (GameMode::Creative, Difficulty::Hard, true)
        );
        assert!(config.force_gamemode && config.allow_flight && !config.white_list && config.enforce_whitelist);
        assert_eq!((config.view_distance, config.simulation_distance), (6, 4));
        assert_eq!((config.spawn_protection, config.player_idle_timeout), (0, 15));
        assert_eq!((config.op_permission_level, config.function_permission_level), (3, 4));
        assert_eq!(config.pause_when_empty_seconds, 0);
        assert!(!config.log_ips);
    }

    /// `Properties.load`'s syntax: separators, comments, continuations and
    /// escapes.
    #[test]
    fn javas_properties_syntax() {
        let p =
            Properties::parse("# comment\n! also\n  a = 1\nb:2\nc 3\nd\\ e=4\nf=one \\\n    two\ng=\\u0041\\t\r\nh\n");
        let get = |k: &str| p.entries.get(k).map(String::as_str);
        assert_eq!(get("a"), Some("1"));
        assert_eq!(get("b"), Some("2"));
        assert_eq!(get("c"), Some("3"));
        assert_eq!(get("d e"), Some("4"));
        assert_eq!(get("f"), Some("one two"));
        assert_eq!(get("g"), Some("A\t"));
        assert_eq!(get("h"), Some(""));
        assert_eq!(p.entries.len(), 7);
        // A UTF-16 surrogate pair is one character; a lone one is left.
        assert_eq!(unescape("\\uD83D\\uDE00!"), "\u{1F600}!");
        assert_eq!(unescape("\\uD83Dx"), "uD83Dx");
        assert_eq!(escape(" a b", false), "\\ a b");
        assert_eq!(escape("a b", true), "a\\ b");
    }

    #[test]
    fn dates_as_java_writes_them() {
        assert_eq!(java_date(1_796_978_455), "Fri Dec 11 08:40:55 UTC 2026");
        assert_eq!(java_date(0), "Thu Jan 01 00:00:00 UTC 1970");
    }
}
