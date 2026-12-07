//! Reading a pack's `.zip` (`FilePackResources`): the central directory's
//! entries, stored or deflated. Zip64, encrypted and other compression
//! methods are refused entry by entry, as a Java `ZipFile` would fail them.

use std::collections::BTreeMap;

/// The most one entry may inflate to, so a hostile archive can't exhaust
/// memory (no vanilla data file comes near it).
const MOST_PER_FILE: usize = 64 << 20;

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// An archive's files by path, and the entries that couldn't be read.
pub type Entries = (BTreeMap<String, Vec<u8>>, Vec<String>);

/// Every file in the archive by its path (directories left out), or why
/// the archive can't be opened. Entries that can't be read are listed in
/// the second list with the reason.
pub fn read(bytes: &[u8]) -> Result<Entries, String> {
    // The end of central directory record sits in the last 64 KiB + 22.
    let floor = bytes.len().saturating_sub(65_557);
    let end = (floor..bytes.len().saturating_sub(21))
        .rev()
        .find(|&i| u32_at(bytes, i) == Some(0x0605_4b50))
        .ok_or("not a zip file (no end of central directory)")?;
    let count = u16_at(bytes, end + 10).ok_or("cut-off zip")? as usize;
    let mut at = u32_at(bytes, end + 16).ok_or("cut-off zip")? as usize;
    let mut files = BTreeMap::new();
    let mut problems = Vec::new();
    for _ in 0..count {
        if u32_at(bytes, at) != Some(0x0201_4b50) {
            return Err("damaged central directory".into());
        }
        let field = |o: usize| u16_at(bytes, at + o).ok_or("cut-off zip");
        let flags = field(8)?;
        let method = field(10)?;
        let compressed = u32_at(bytes, at + 20).ok_or("cut-off zip")?;
        let size = u32_at(bytes, at + 24).ok_or("cut-off zip")?;
        let (name_len, extra_len, comment_len) = (field(28)? as usize, field(30)? as usize, field(32)? as usize);
        let local = u32_at(bytes, at + 42).ok_or("cut-off zip")? as usize;
        let name_bytes = bytes.get(at + 46..at + 46 + name_len).ok_or("cut-off zip")?;
        let name = String::from_utf8_lossy(name_bytes).replace('\\', "/");
        at += 46 + name_len + extra_len + comment_len;
        if name.ends_with('/') {
            continue;
        }
        match entry(bytes, flags, method, compressed, size, local) {
            Ok(data) => {
                files.insert(name, data);
            }
            Err(e) => problems.push(format!("{name}: {e}")),
        }
    }
    Ok((files, problems))
}

fn entry(bytes: &[u8], flags: u16, method: u16, compressed: u32, size: u32, local: usize) -> Result<Vec<u8>, String> {
    if flags & 1 != 0 {
        return Err("encrypted entry".into());
    }
    if compressed == u32::MAX || size == u32::MAX {
        return Err("zip64 entry".into());
    }
    if u32_at(bytes, local) != Some(0x0403_4b50) {
        return Err("damaged local header".into());
    }
    let skip = u16_at(bytes, local + 26).ok_or("cut-off zip")? as usize
        + u16_at(bytes, local + 28).ok_or("cut-off zip")? as usize;
    let start = local + 30 + skip;
    let data = bytes.get(start..start + compressed as usize).ok_or("cut-off entry")?;
    match method {
        0 => Ok(data.to_vec()),
        8 => miniz_oxide::inflate::decompress_to_vec_with_limit(data, MOST_PER_FILE)
            .map_err(|e| format!("bad deflate data ({:?})", e.status)),
        m => Err(format!("unsupported compression method {m}")),
    }
}

/// A stored (uncompressed) archive of `files`, for tests and `/datapack`'s
/// own fixtures.
pub fn write_stored(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut directory = Vec::new();
    for (name, data) in files {
        let crc = crc32(data);
        let offset = out.len() as u32;
        let header = |sig: u32, central: bool| {
            let mut h = Vec::new();
            h.extend_from_slice(&sig.to_le_bytes());
            if central {
                h.extend_from_slice(&20u16.to_le_bytes());
            }
            h.extend_from_slice(&20u16.to_le_bytes()); // version needed
            h.extend_from_slice(&0u16.to_le_bytes()); // flags
            h.extend_from_slice(&0u16.to_le_bytes()); // stored
            h.extend_from_slice(&0u32.to_le_bytes()); // time and date
            h.extend_from_slice(&crc.to_le_bytes());
            h.extend_from_slice(&(data.len() as u32).to_le_bytes());
            h.extend_from_slice(&(data.len() as u32).to_le_bytes());
            h.extend_from_slice(&(name.len() as u16).to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes()); // extra
            if central {
                h.extend_from_slice(&[0; 6]); // comment length, disk, internal attributes
                h.extend_from_slice(&0u32.to_le_bytes()); // external attributes
                h.extend_from_slice(&offset.to_le_bytes());
            }
            h.extend_from_slice(name.as_bytes());
            h
        };
        out.extend(header(0x0403_4b50, false));
        out.extend_from_slice(data);
        directory.extend(header(0x0201_4b50, true));
    }
    let start = out.len() as u32;
    out.extend_from_slice(&directory);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(directory.len() as u32).to_le_bytes());
    out.extend_from_slice(&start.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stored_and_deflated_entries_read_back() {
        let zip = write_stored(&[("pack.mcmeta", b"{}"), ("data/a/recipe/b.json", b"[1]")]);
        let (files, problems) = read(&zip).unwrap();
        assert!(problems.is_empty());
        assert_eq!(files["pack.mcmeta"], b"{}");
        assert_eq!(files["data/a/recipe/b.json"], b"[1]");
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        // A deflated entry: patch method 8 in over a raw deflate stream.
        let text = b"hello hello hello hello";
        let packed = miniz_oxide::deflate::compress_to_vec(text, 6);
        let mut zip = write_stored(&[("x.txt", &packed)]);
        for sig in [0x0403_4b50u32, 0x0201_4b50] {
            let at = zip.windows(4).position(|w| w == sig.to_le_bytes()).unwrap();
            let method = at + if sig == 0x0403_4b50 { 8 } else { 10 };
            zip[method] = 8;
            // The uncompressed size.
            let size = at + if sig == 0x0403_4b50 { 22 } else { 24 };
            zip[size..size + 4].copy_from_slice(&(text.len() as u32).to_le_bytes());
        }
        assert_eq!(read(&zip).unwrap().0["x.txt"], text);
        assert!(read(b"not a zip at all").is_err());
    }
}
