//! A small read-only zip reader for pack archives (Java's
//! `FilePackResources` opens them with `java.util.zip.ZipFile`): the
//! central directory is read once, and an entry is read from disk when it
//! is asked for, stored or deflated (`miniz_oxide`). Encrypted entries and
//! zip64 archives are not read.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::checksum::crc32;

/// The most one entry may inflate to, so a hostile archive can't exhaust
/// memory (no vanilla-sized pack file comes near it).
pub const MAX_ENTRY: usize = 256 << 20;

/// The largest central directory read: 65535 entries with 900-byte names
/// fit, and a corrupt size can't make the reader allocate the whole file.
const MAX_DIRECTORY: u32 = 64 << 20;

#[derive(Clone, Copy, Debug)]
struct Entry {
    method: u16,
    crc: u32,
    encrypted: bool,
    compressed: u32,
    size: u32,
    local: u32,
    /// v1.13 Track 0: stored as a Unix symbolic link.
    link: bool,
}

/// An opened archive: its entries by name.
#[derive(Debug)]
pub struct Zip {
    path: PathBuf,
    entries: HashMap<String, Entry>,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

impl Zip {
    /// Reads `path`'s central directory.
    pub fn open(path: &Path) -> Result<Zip, String> {
        let mut file = File::open(path).map_err(|e| e.to_string())?;
        let len = file.metadata().map_err(|e| e.to_string())?.len();
        // The end of central directory record is in the last 22 bytes plus
        // a comment of at most 65535.
        let tail_len = len.min(22 + 65535);
        let mut tail = vec![0; tail_len as usize];
        file.seek(SeekFrom::Start(len - tail_len)).map_err(|e| e.to_string())?;
        file.read_exact(&mut tail).map_err(|e| e.to_string())?;
        let eocd = (0..tail.len().saturating_sub(21))
            .rev()
            .find(|&i| tail[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
            .ok_or("not a zip archive")?;
        let count = u16_at(&tail, eocd + 10).ok_or("bad zip")? as usize;
        let size = u32_at(&tail, eocd + 12).ok_or("bad zip")?;
        let offset = u32_at(&tail, eocd + 16).ok_or("bad zip")?;
        if count == 0xFFFF || size == u32::MAX || offset == u32::MAX {
            return Err("zip64 archives are not supported".into());
        }
        if size > MAX_DIRECTORY || u64::from(offset) + u64::from(size) > len {
            return Err("bad zip central directory".into());
        }
        let mut dir = vec![0; size as usize];
        file.seek(SeekFrom::Start(offset.into())).map_err(|e| e.to_string())?;
        file.read_exact(&mut dir).map_err(|e| e.to_string())?;
        let mut entries = HashMap::with_capacity(count);
        let mut at = 0;
        for _ in 0..count {
            if u32_at(&dir, at) != Some(0x0201_4b50) {
                return Err("bad zip central directory".into());
            }
            let flags = u16_at(&dir, at + 8).ok_or("bad zip")?;
            let method = u16_at(&dir, at + 10).ok_or("bad zip")?;
            let crc = u32_at(&dir, at + 16).ok_or("bad zip")?;
            let compressed = u32_at(&dir, at + 20).ok_or("bad zip")?;
            let size = u32_at(&dir, at + 24).ok_or("bad zip")?;
            let name_len = u16_at(&dir, at + 28).ok_or("bad zip")? as usize;
            let extra_len = u16_at(&dir, at + 30).ok_or("bad zip")? as usize;
            let comment_len = u16_at(&dir, at + 32).ok_or("bad zip")? as usize;
            // The high half of the external attributes is a Unix file mode.
            let mode = u32_at(&dir, at + 38).ok_or("bad zip")? >> 16;
            let link = mode & 0o170_000 == 0o120_000;
            let local = u32_at(&dir, at + 42).ok_or("bad zip")?;
            let name = dir.get(at + 46..at + 46 + name_len).ok_or("bad zip")?;
            at += 46 + name_len + extra_len + comment_len;
            // Keep unreadable entries listed. Otherwise a partly
            // encrypted pack would appear to have loaded successfully.
            if name.ends_with(b"/") {
                continue;
            }
            let name = String::from_utf8_lossy(name).replace('\\', "/");
            entries.entry(name).or_insert(Entry {
                method,
                crc,
                encrypted: flags & 1 != 0,
                compressed,
                size,
                local,
                link,
            });
        }
        Ok(Zip { path: path.to_path_buf(), entries })
    }

    pub fn contains(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    /// Every entry's name.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    /// The size entry `name`'s directory record says it inflates to. A
    /// read never returns more: an entry that inflates to anything else
    /// isn't read.
    pub fn size(&self, name: &str) -> Option<usize> {
        Some(self.entries.get(name)?.size as usize)
    }

    /// v1.13 Track 0: whether entry `name` is a symbolic link, whose bytes
    /// are the path it points to.
    pub fn is_link(&self, name: &str) -> bool {
        self.entries.get(name).is_some_and(|e| e.link)
    }

    /// The bytes of entry `name`, if it is there and can be read.
    pub fn read(&self, name: &str) -> Option<Vec<u8>> {
        self.read_with_limit(name, MAX_ENTRY)
    }

    /// [`Zip::read`], but the entry may inflate to at most `limit` bytes
    /// (and never past [`MAX_ENTRY`]).
    pub fn read_with_limit(&self, name: &str, limit: usize) -> Option<Vec<u8>> {
        self.read_entry(name, limit, false)
    }

    /// World data has to pass validation before a live install. Keep the
    /// stricter checksum check here separate from resource pack loading,
    /// where Java's ZipFile reads even a mismatching central-directory CRC.
    pub(crate) fn read_data(&self, name: &str, limit: usize) -> Option<Vec<u8>> {
        self.read_entry(name, limit, true)
    }

    fn read_entry(&self, name: &str, limit: usize, verify_crc: bool) -> Option<Vec<u8>> {
        let e = *self.entries.get(name)?;
        let limit = limit.min(MAX_ENTRY);
        // Deflate never makes data larger than about the input, and a stored
        // entry is its own size, so neither may claim past the limit.
        if e.size as usize > limit || e.compressed as usize > MAX_ENTRY || (e.method == 0 && e.compressed != e.size) {
            log::warn!("{}: {name} is too large", self.path.display());
            return None;
        }
        let read = || -> Result<Vec<u8>, String> {
            if e.encrypted {
                return Err("encrypted entries are not supported".into());
            }
            let mut file = File::open(&self.path).map_err(|e| e.to_string())?;
            let mut header = [0; 30];
            file.seek(SeekFrom::Start(e.local.into())).map_err(|e| e.to_string())?;
            file.read_exact(&mut header).map_err(|e| e.to_string())?;
            if u32_at(&header, 0) != Some(0x0403_4b50) {
                return Err("bad local header".into());
            }
            let skip = u16_at(&header, 26).unwrap_or(0) as u64 + u16_at(&header, 28).unwrap_or(0) as u64;
            file.seek(SeekFrom::Current(skip as i64)).map_err(|e| e.to_string())?;
            // Read what is there rather than allocating what the directory
            // claims, so a lying entry can't ask for gigabytes.
            let mut data = Vec::new();
            file.take(e.compressed.into()).read_to_end(&mut data).map_err(|e| e.to_string())?;
            if data.len() != e.compressed as usize {
                return Err("entry runs past the end of the archive".into());
            }
            let bytes = match e.method {
                0 => data,
                8 => {
                    let out = miniz_oxide::inflate::decompress_to_vec_with_limit(&data, e.size as usize)
                        .map_err(|e| format!("inflate: {e:?}"))?;
                    if out.len() != e.size as usize {
                        return Err(format!("inflated to {} bytes, not {}", out.len(), e.size));
                    }
                    out
                }
                m => return Err(format!("compression method {m} is not supported")),
            };
            if verify_crc && crc32(&bytes) != e.crc {
                return Err("entry checksum mismatch".into());
            }
            Ok(bytes)
        };
        read().map_err(|err| log::warn!("{}: can't read {name}: {err}", self.path.display())).ok()
    }
}

/// Writes a zip archive of `files` (name, bytes), stored or deflated: the
/// tests' and tools' packs.
pub fn write(files: &[(&str, &[u8])], deflate: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let (method, body) =
            if deflate { (8u16, miniz_oxide::deflate::compress_to_vec(data, 6)) } else { (0, data.to_vec()) };
        let offset = out.len() as u32;
        let crc = crc32(data);
        let head = |sig: u32, central: bool| {
            let mut h = Vec::new();
            h.extend_from_slice(&sig.to_le_bytes());
            if central {
                h.extend_from_slice(&20u16.to_le_bytes());
            }
            h.extend_from_slice(&20u16.to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes());
            h.extend_from_slice(&method.to_le_bytes());
            h.extend_from_slice(&[0; 4]);
            h.extend_from_slice(&crc.to_le_bytes());
            h.extend_from_slice(&(body.len() as u32).to_le_bytes());
            h.extend_from_slice(&(data.len() as u32).to_le_bytes());
            h.extend_from_slice(&(name.len() as u16).to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes());
            if central {
                // Comment length, disk, internal and external attributes.
                h.extend_from_slice(&[0; 10]);
                h.extend_from_slice(&offset.to_le_bytes());
            }
            h.extend_from_slice(name.as_bytes());
            h
        };
        out.extend(head(0x0403_4b50, false));
        out.extend(&body);
        central.extend(head(0x0201_4b50, true));
    }
    let start = out.len() as u32;
    out.extend(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&start.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_and_deflated_entries_read_back() {
        let dir = std::env::temp_dir().join(format!("vc-zip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let big = vec![7u8; 5000];
        for deflate in [false, true] {
            let path = dir.join(format!("p{deflate}.zip"));
            std::fs::write(&path, write(&[("pack.mcmeta", b"{}"), ("assets/a/b.txt", &big)], deflate)).unwrap();
            let zip = Zip::open(&path).unwrap();
            assert!(zip.contains("pack.mcmeta") && !zip.contains("assets/"));
            assert_eq!(zip.read("pack.mcmeta").unwrap(), b"{}");
            assert_eq!(zip.read("assets/a/b.txt").unwrap(), big);
            assert!(zip.read("missing").is_none());
            let mut stale = write(&[("pack.mcmeta", b"{}")], deflate);
            let central = stale.windows(4).position(|w| w == [0x50, 0x4b, 0x01, 0x02]).unwrap();
            stale[central + 16] ^= 1;
            std::fs::write(&path, stale).unwrap();
            let zip = Zip::open(&path).unwrap();
            assert_eq!(zip.read("pack.mcmeta").unwrap(), b"{}");
            assert!(zip.read_data("pack.mcmeta", MAX_ENTRY).is_none());
        }
        // A deflated entry that inflates to a size other than the one its
        // directory gives isn't read.
        let mut lying = write(&[("a.txt", &big)], true);
        let central = lying.windows(4).position(|w| w == [0x50, 0x4b, 0x01, 0x02]).unwrap();
        lying[central + 24..central + 28].copy_from_slice(&4999u32.to_le_bytes());
        std::fs::write(dir.join("lying.zip"), lying).unwrap();
        assert!(Zip::open(&dir.join("lying.zip")).unwrap().read("a.txt").is_none());
        std::fs::write(dir.join("bad.zip"), b"not a zip at all, just text").unwrap();
        assert!(Zip::open(&dir.join("bad.zip")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
