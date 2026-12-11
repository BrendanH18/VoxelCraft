//! v1.11 Track 3: the Multiplayer screen's saved servers, kept as Java
//! 26.4's client keeps them (`ServerList`, `ServerData`): `servers.dat`,
//! uncompressed NBT (`NbtIo.write`) with a `servers` list of compounds
//! holding `name`, `ip`, an optional `icon` (base64 PNG), an optional
//! `acceptTextures`, an optional `acceptedCodeOfConduct` and `hidden`.
//! Hidden entries are the addresses typed on Direct Connection: kept, at
//! most [`MAX_HIDDEN`], but not listed, until Add Server names one.
//!
//! The file sits beside `options.txt` (VoxelCraft's `saves` folder, where
//! Java's sits in the game directory). A missing or unreadable file is an
//! empty list, as Java's `load` logs "Couldn't load server list" and
//! carries on.

use std::path::Path;

use crate::nbt::{Compound, Tag};

/// The file's name (`ServerList`).
pub const FILE: &str = "servers.dat";
/// Java's backup of the previous file (`Util.safeReplaceFile`).
pub const BACKUP: &str = "servers.dat_old";
/// `ServerList.MAX_HIDDEN_SERVERS`.
pub const MAX_HIDDEN: usize = 16;
/// `ManageServerScreen`'s address field (`setMaxLength(128)`).
pub const ADDRESS_MAX: usize = 128;
/// `EditBox`'s default length, which the name field keeps.
pub const NAME_MAX: usize = 32;
/// Larger files are not read: a list of a few hundred servers with icons
/// is far smaller (Java reads any size).
pub const MAX_FILE_BYTES: u64 = 16 << 20;

/// One saved server (`ServerData`'s saved fields).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerData {
    pub name: String,
    pub ip: String,
    /// The PNG the server last sent as its favicon (`iconBytes`).
    pub icon: Option<Vec<u8>>,
    /// `acceptTextures`: `Some(true)` Enabled, `Some(false)` Disabled and
    /// `None` Prompt (`ServerPackStatus`). VoxelCraft sends no server
    /// resource packs, so the screen has no button for it; the value is
    /// kept as it was read.
    pub accept_textures: Option<bool>,
    /// `acceptedCodeOfConduct`: the hash of the code of conduct accepted
    /// for this server, 0 for none. VoxelCraft has no code of conduct
    /// screen; the value is kept.
    pub accepted_code_of_conduct: i32,
}

impl ServerData {
    pub fn new(name: &str, ip: &str) -> Self {
        Self { name: name.into(), ip: ip.into(), ..Self::default() }
    }

    /// `ServerData.write`.
    fn write(&self) -> Compound {
        let mut tag = Compound::new();
        tag.put("name", Tag::string(self.name.clone()));
        tag.put("ip", Tag::string(self.ip.clone()));
        // An icon too long for an NBT string is left out rather than cut
        // short (Java's `writeUTF` throws, and the whole save fails).
        if let Some(text) = self.icon.as_deref().map(super::status::base64_encode)
            && text.len() <= usize::from(u16::MAX)
        {
            tag.put("icon", Tag::string(text));
        }
        if let Some(accept) = self.accept_textures {
            tag.put("acceptTextures", Tag::bool(accept));
        }
        if self.accepted_code_of_conduct != 0 {
            tag.put("acceptedCodeOfConduct", Tag::Int(self.accepted_code_of_conduct));
        }
        tag
    }

    /// `ServerData.read`: missing or mistyped fields take their defaults,
    /// and an icon that isn't base64 is dropped.
    fn read(tag: &Compound) -> Self {
        let text = |key| tag.string(key).unwrap_or_default().to_string();
        Self {
            name: text("name"),
            ip: text("ip"),
            icon: tag.string("icon").and_then(super::status::base64_decode),
            accept_textures: tag.boolean("acceptTextures"),
            accepted_code_of_conduct: tag.int("acceptedCodeOfConduct").unwrap_or(0),
        }
    }
}

/// The saved list (`ServerList`): the listed servers in order, then the
/// hidden ones, newest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerList {
    pub servers: Vec<ServerData>,
    pub hidden: Vec<ServerData>,
}

impl ServerList {
    /// `ServerList.load`: an empty list when the file is missing; also,
    /// logged, when it can't be read.
    pub fn load(dir: &Path) -> Self {
        let path = dir.join(FILE);
        match read_file(&path) {
            Ok(Some(bytes)) => match Self::from_bytes(&bytes) {
                Ok(list) => list,
                Err(e) => {
                    log::error!("Couldn't load server list {}: {e}", path.display());
                    Self::default()
                }
            },
            Ok(None) => Self::default(),
            Err(e) => {
                log::error!("Couldn't load server list {}: {e}", path.display());
                Self::default()
            }
        }
    }

    /// The file's contents read as Java reads them. A root that isn't a
    /// compound is an error; entries that aren't compounds are skipped.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let root = crate::nbt::binary::read_uncompressed(bytes)?;
        let mut list = Self::default();
        for entry in root.list("servers").unwrap_or_default() {
            let Tag::Compound(tag) = entry else { continue };
            let server = ServerData::read(tag);
            if tag.boolean("hidden").unwrap_or(false) {
                list.hidden.push(server);
            } else {
                list.servers.push(server);
            }
        }
        Ok(list)
    }

    /// The file's contents as `ServerList.save` writes them.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut servers = Vec::with_capacity(self.servers.len() + self.hidden.len());
        for (list, hidden) in [(&self.servers, false), (&self.hidden, true)] {
            for server in list {
                let mut tag = server.write();
                tag.put("hidden", Tag::bool(hidden));
                servers.push(Tag::Compound(tag));
            }
        }
        let mut root = Compound::new();
        root.put("servers", Tag::List(servers));
        crate::nbt::binary::write_uncompressed(&root)
    }

    /// `ServerList.save`: a new file, then `Util.safeReplaceFile` (the
    /// previous file becomes `servers.dat_old`, and comes back if the new
    /// one can't take its place). Java logs a failure and carries on; so
    /// does the screen, with what this returns. A list [`load`](Self::load)
    /// couldn't read back is not written.
    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let result = (|| {
            let bytes = self.to_bytes();
            if bytes.len() as u64 > MAX_FILE_BYTES {
                return Err(std::io::Error::other(format!("{} bytes is too large", bytes.len())));
            }
            std::fs::create_dir_all(dir)?;
            let (path, tmp, backup) = (dir.join(FILE), dir.join("servers.dat.tmp"), dir.join(BACKUP));
            let mut file = crate::world::storage::create_replacing(&tmp)?;
            std::io::Write::write_all(&mut file, &bytes)?;
            file.sync_all()?;
            drop(file);
            let backed_up = path.exists();
            if backed_up {
                match std::fs::remove_file(&backup) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                    _ => {}
                }
                std::fs::rename(&path, &backup)?;
            }
            std::fs::rename(&tmp, &path).inspect_err(|_| {
                // `safeReplaceOrMoveFile`'s rollback: "restore … from …".
                if backed_up {
                    let _ = std::fs::rename(&backup, &path);
                }
            })
        })();
        result.map_err(|e| {
            log::error!("Couldn't save server list in {}: {e}", dir.display());
            e.to_string()
        })
    }

    /// `ServerList.get(String)`: the listed or hidden server at `ip`.
    pub fn find(&self, ip: &str) -> Option<&ServerData> {
        self.servers.iter().chain(&self.hidden).find(|s| s.ip == ip)
    }

    /// `ServerList.unhide`: moves the hidden server at `ip` to the end of
    /// the list, returning its index there.
    pub fn unhide(&mut self, ip: &str) -> Option<usize> {
        let i = self.hidden.iter().position(|s| s.ip == ip)?;
        self.servers.push(self.hidden.remove(i));
        Some(self.servers.len() - 1)
    }

    /// `ServerList.add`: listed at the end, or hidden at the front (the
    /// oldest hidden ones beyond [`MAX_HIDDEN`] dropped).
    pub fn add(&mut self, server: ServerData, hidden: bool) {
        if hidden {
            self.hidden.insert(0, server);
            self.hidden.truncate(MAX_HIDDEN);
        } else {
            self.servers.push(server);
        }
    }

    /// The Add Server callback (`JoinMultiplayerScreen.addServerCallback`):
    /// a hidden entry with the same address is listed with the new name;
    /// otherwise the server is added. Returns its index.
    pub fn add_named(&mut self, server: ServerData) -> usize {
        match self.unhide(&server.ip) {
            Some(i) => {
                let listed = &mut self.servers[i];
                listed.name = server.name;
                listed.icon = server.icon;
                i
            }
            None => {
                self.servers.push(server);
                self.servers.len() - 1
            }
        }
    }

    /// Direct Connection's callback (`directJoinCallback`): an address not
    /// saved yet is kept as a hidden entry.
    pub fn remember_direct(&mut self, name: &str, ip: &str) -> bool {
        if self.find(ip).is_some() {
            return false;
        }
        self.add(ServerData::new(name, ip), true);
        true
    }

    /// `ServerList.swap`.
    pub fn swap(&mut self, a: usize, b: usize) {
        if a < self.servers.len() && b < self.servers.len() {
            self.servers.swap(a, b);
        }
    }
}

/// The file's bytes, `None` when there is none. A link, a folder or an
/// oversized file is an error.
fn read_file(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    if !meta.is_file() {
        return Err("not a regular file".into());
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!("{} bytes is too large", meta.len()));
    }
    std::fs::read(path).map(Some).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("voxelcraft-servers-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Java's `DataOutput.writeUTF` for ASCII: a big-endian length, then
    /// the bytes.
    fn utf(out: &mut Vec<u8>, s: &str) {
        out.extend((s.len() as u16).to_be_bytes());
        out.extend(s.as_bytes());
    }

    fn string_tag(out: &mut Vec<u8>, name: &str, value: &str) {
        out.push(8);
        utf(out, name);
        utf(out, value);
    }

    fn byte_tag(out: &mut Vec<u8>, name: &str, value: u8) {
        out.push(1);
        utf(out, name);
        out.push(value);
    }

    /// `servers.dat` byte for byte as Java 26.4's `ServerList.save` writes
    /// it (`NbtIo.write`: an unnamed root compound, no compression): a
    /// listed server with an icon and Server Resource Packs Enabled, a
    /// listed server left at Prompt with an accepted code of conduct, and
    /// a hidden Direct Connection address.
    fn java_fixture() -> Vec<u8> {
        let mut b = vec![10];
        utf(&mut b, "");
        b.push(9);
        utf(&mut b, "servers");
        b.push(10);
        b.extend(3i32.to_be_bytes());
        // `ServerData.write`, then `putBoolean("hidden", …)`.
        string_tag(&mut b, "name", "Home Server");
        string_tag(&mut b, "ip", "192.168.1.20:25565");
        string_tag(&mut b, "icon", "iVBORw0KGgo=");
        byte_tag(&mut b, "acceptTextures", 1);
        byte_tag(&mut b, "hidden", 0);
        b.push(0);
        string_tag(&mut b, "name", "Minecraft Server");
        string_tag(&mut b, "ip", "play.example.net");
        b.push(3);
        utf(&mut b, "acceptedCodeOfConduct");
        b.extend((-1_234_567i32).to_be_bytes());
        byte_tag(&mut b, "hidden", 0);
        b.push(0);
        string_tag(&mut b, "name", "Minecraft Server");
        string_tag(&mut b, "ip", "10.0.0.5:4000");
        byte_tag(&mut b, "hidden", 1);
        b.push(0);
        b.push(0);
        b
    }

    #[test]
    fn javas_file_reads_and_writes_back_byte_for_byte() {
        let bytes = java_fixture();
        let list = ServerList::from_bytes(&bytes).unwrap();
        assert_eq!(list.servers.len(), 2);
        assert_eq!(list.hidden.len(), 1);
        let home = &list.servers[0];
        assert_eq!((home.name.as_str(), home.ip.as_str()), ("Home Server", "192.168.1.20:25565"));
        assert_eq!(home.icon.as_deref(), Some(&[0x89, b'P', b'N', b'G', 13, 10, 26, 10][..]));
        assert_eq!(home.accept_textures, Some(true));
        let other = &list.servers[1];
        assert_eq!(
            (other.accept_textures, other.accepted_code_of_conduct, other.icon.is_none()),
            (None, -1_234_567, true)
        );
        assert_eq!(list.hidden[0].ip, "10.0.0.5:4000");
        // Java writes the same fields in the same order, so the bytes match.
        assert_eq!(list.to_bytes(), bytes);
    }

    #[test]
    fn saves_round_trip_and_keep_the_previous_file() {
        let dir = temp("round-trip");
        let mut list = ServerList::default();
        list.add(ServerData::new("A", "a.example:1"), false);
        list.add(ServerData { icon: Some(vec![1, 2, 3, 4, 5]), ..ServerData::new("B", "b.example") }, false);
        assert!(list.remember_direct("VoxelCraft Server", "c.example:3"));
        assert!(!list.remember_direct("VoxelCraft Server", "a.example:1"), "already saved");
        list.save(&dir).unwrap();
        assert_eq!(ServerList::load(&dir), list);
        assert!(!dir.join(BACKUP).exists());
        list.swap(0, 1);
        list.save(&dir).unwrap();
        assert_eq!(ServerList::load(&dir), list);
        assert_eq!(ServerList::from_bytes(&std::fs::read(dir.join(BACKUP)).unwrap()).unwrap().servers[0].name, "A");
        assert!(!dir.join("servers.dat.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An icon whose base64 text is too long for an NBT string is left
    /// out, not saved cut short as a broken PNG.
    #[test]
    fn an_icon_too_long_for_nbt_is_left_out() {
        let fits = ServerData { icon: Some(vec![7; 49_000]), ..ServerData::new("A", "a.example") };
        let huge = ServerData { icon: Some(vec![7; 50_000]), ..ServerData::new("B", "b.example") };
        let list = ServerList { servers: vec![fits.clone(), huge], hidden: Vec::new() };
        let read = ServerList::from_bytes(&list.to_bytes()).unwrap();
        assert_eq!(read.servers[0], fits);
        assert_eq!(read.servers[1], ServerData::new("B", "b.example"));
    }

    #[test]
    fn missing_or_corrupt_files_are_an_empty_list() {
        let dir = temp("corrupt");
        assert_eq!(ServerList::load(&dir), ServerList::default());
        std::fs::write(dir.join(FILE), b"not nbt at all").unwrap();
        assert_eq!(ServerList::load(&dir), ServerList::default());
        let mut truncated = java_fixture();
        truncated.truncate(40);
        std::fs::write(dir.join(FILE), &truncated).unwrap();
        assert_eq!(ServerList::load(&dir), ServerList::default());
        // A gzip file (as `NbtIo.read` would refuse) is not a list either.
        std::fs::write(dir.join(FILE), crate::nbt::binary::write_compressed(&Compound::new())).unwrap();
        assert_eq!(ServerList::load(&dir), ServerList::default());
        // A list of something else is skipped (`compoundStream`); an entry
        // with missing fields and a bad icon reads as Java reads it.
        let mut root = Compound::new();
        root.put("servers", Tag::List(vec![Tag::Int(4), Tag::Int(5)]));
        std::fs::write(dir.join(FILE), crate::nbt::binary::write_uncompressed(&root)).unwrap();
        assert_eq!(ServerList::load(&dir), ServerList::default());
        let mut odd = Compound::new();
        odd.put("ip", Tag::string("x.example"));
        odd.put("icon", Tag::string("not base64!"));
        root.put("servers", Tag::List(vec![Tag::Compound(odd)]));
        std::fs::write(dir.join(FILE), crate::nbt::binary::write_uncompressed(&root)).unwrap();
        let list = ServerList::load(&dir);
        assert_eq!(list.servers, [ServerData::new("", "x.example")]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn add_server_unhides_a_direct_connection_address() {
        let mut list = ServerList::default();
        for i in 0..20 {
            list.remember_direct("VoxelCraft Server", &format!("h{i}.example"));
        }
        assert_eq!(list.hidden.len(), MAX_HIDDEN);
        assert_eq!(list.hidden[0].ip, "h19.example", "newest first");
        assert_eq!(list.add_named(ServerData::new("Named", "h19.example")), 0);
        assert_eq!((list.servers[0].name.as_str(), list.hidden.len()), ("Named", MAX_HIDDEN - 1));
        assert_eq!(list.add_named(ServerData::new("New", "new.example")), 1);
    }
}
