//! v1.8 Track 6: Java's binary NBT (`NbtIo`), as a data pack's structure
//! templates (`data/<ns>/structure/*.nbt`) store it: a named root compound,
//! gzip compressed (`NbtIo.readCompressed`) or not.
//!
//! Strings are Java's modified UTF-8 (`DataInput.readUTF`). Reading stops at
//! Java's depth limit (512) and at [`MOST_BYTES`] of inflated data, the
//! quota `NbtAccounter.uncompressedQuota` gives.

use super::{Compound, Tag};
use crate::checksum::crc32;

/// `NbtAccounter.uncompressedQuota`: 100 MiB.
pub const MOST_BYTES: usize = 104_857_600;
/// Limit both the structure file and its inflated payload.
pub(crate) const STRUCTURE_BYTES: usize = 16 * 1024 * 1024;
/// `NbtAccounter.DEFAULT_MAX_DEPTH`.
const MOST_DEPTH: usize = 512;

/// Reads a root compound, inflating it first when it is gzip compressed.
pub fn read(bytes: &[u8]) -> Result<Compound, String> {
    if bytes.starts_with(&[0x1f, 0x8b]) { read_uncompressed(&gunzip(bytes)?) } else { read_uncompressed(bytes) }
}

/// `NbtIo.read`: the root is a named compound (its name is ignored).
pub fn read_uncompressed(bytes: &[u8]) -> Result<Compound, String> {
    read_root(bytes, usize::MAX, MOST_DEPTH, usize::MAX)
}

/// A structure can be requested repeatedly by redstone. Limit allocations
/// as well as bytes (a list can hold millions of tiny tags, and very wide
/// compounds are expensive to build). Leave the general reader unchanged.
pub(crate) fn read_structure(bytes: &[u8]) -> Result<Compound, String> {
    read_template(bytes, STRUCTURE_BYTES, 1_500_000)
}

/// Packs can supply larger templates for `/place template` than can
/// be captured by a structure block. Bound tags as well as input bytes.
pub(crate) fn read_pack_template(bytes: &[u8]) -> Result<Compound, String> {
    read_template(bytes, 64 * 1024 * 1024, 3_000_000)
}

fn read_template(bytes: &[u8], limit: usize, tags: usize) -> Result<Compound, String> {
    if bytes.len() > limit {
        return Err(format!("Template exceeds {limit} bytes"));
    }
    let raw;
    let bytes = if bytes.starts_with(&[0x1f, 0x8b]) {
        raw = inflate_gzip(bytes, limit)?;
        &raw[..]
    } else {
        bytes
    };
    read_root(bytes, tags, 64, 1024)
}

fn read_root(bytes: &[u8], tags: usize, depth: usize, fields: usize) -> Result<Compound, String> {
    let mut r = Bytes { data: bytes, at: 0, tags, depth, fields };
    if r.u8()? != 10 {
        return Err("Root tag must be a named compound tag".into());
    }
    r.string()?;
    match r.payload(10, 0)? {
        Tag::Compound(c) => Ok(c),
        _ => unreachable!("a compound's payload"),
    }
}

/// v1.11 Track 3: `NbtIo.write`: a root compound named "", uncompressed
/// (the client's `servers.dat`).
pub fn write_uncompressed(root: &Compound) -> Vec<u8> {
    let mut raw = vec![10];
    put_string(&mut raw, "");
    put_compound(&mut raw, root);
    raw
}

/// `NbtIo.writeCompressed`: a root compound named "", gzip compressed.
pub fn write_compressed(root: &Compound) -> Vec<u8> {
    gzip(&write_uncompressed(root))
}

/// One gzip member (RFC 1952) holding `raw`. v1.11 Track 1: also a
/// dedicated server's rotated logs (`logs/*.log.gz`).
pub fn gzip(raw: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff];
    out.extend(miniz_oxide::deflate::compress_to_vec(raw, 6));
    out.extend(crc32(raw).to_le_bytes());
    out.extend((raw.len() as u32).to_le_bytes());
    out
}

/// One gzip member (RFC 1952): its header, raw deflate data and trailer.
pub fn gunzip(bytes: &[u8]) -> Result<Vec<u8>, String> {
    inflate_gzip(bytes, MOST_BYTES)
}

fn inflate_gzip(bytes: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    let bad = || "Not in GZIP format".to_string();
    if bytes.len() < 18 || bytes[..3] != [0x1f, 0x8b, 8] {
        return Err(bad());
    }
    let flags = bytes[3];
    let mut at = 10;
    if flags & 4 != 0 {
        let extra = u16::from_le_bytes([*bytes.get(at).ok_or_else(bad)?, *bytes.get(at + 1).ok_or_else(bad)?]);
        at += 2 + usize::from(extra);
    }
    for flag in [8, 16] {
        if flags & flag != 0 {
            at += bytes.get(at..).ok_or_else(bad)?.iter().position(|&b| b == 0).ok_or_else(bad)? + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    let body = bytes.get(at..bytes.len() - 8).ok_or_else(bad)?;
    let out = miniz_oxide::inflate::decompress_to_vec_with_limit(body, limit)
        .map_err(|e| format!("Corrupt GZIP data: {:?}", e.status))?;
    let trailer = &bytes[bytes.len() - 8..];
    let crc = u32::from_le_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
    let size = u32::from_le_bytes([trailer[4], trailer[5], trailer[6], trailer[7]]);
    if crc != crc32(&out) || size != out.len() as u32 {
        return Err("Corrupt GZIP trailer".into());
    }
    Ok(out)
}

struct Bytes<'a> {
    data: &'a [u8],
    at: usize,
    tags: usize,
    depth: usize,
    fields: usize,
}

impl Bytes<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.data.len()).ok_or("Unexpected end of NBT data")?;
        let out = &self.data[self.at..end];
        self.at = end;
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], String> {
        Ok(self.take(N)?.try_into().expect("N bytes"))
    }

    fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_be_bytes(self.array()?))
    }

    fn length(&mut self) -> Result<usize, String> {
        usize::try_from(self.i32()?).map_err(|_| "Negative NBT length".to_string())
    }

    /// `DataInput.readUTF`: a length and modified UTF-8 (CESU-8, with
    /// `C0 80` for NUL).
    fn string(&mut self) -> Result<String, String> {
        let n = u16::from_be_bytes(self.array()?);
        let bytes = self.take(usize::from(n))?;
        let mut units = Vec::with_capacity(bytes.len());
        let mut i = 0;
        let bad = || "Malformed modified UTF-8".to_string();
        while i < bytes.len() {
            let a = u16::from(bytes[i]);
            let cont = |j: usize| bytes.get(j).copied().filter(|b| b & 0xC0 == 0x80).map(u16::from).ok_or_else(bad);
            let (unit, len) = match bytes[i] {
                0x00..=0x7F => (a, 1),
                0xC0..=0xDF => ((a & 0x1F) << 6 | (cont(i + 1)? & 0x3F), 2),
                0xE0..=0xEF => ((a & 0x0F) << 12 | (cont(i + 1)? & 0x3F) << 6 | (cont(i + 2)? & 0x3F), 3),
                _ => return Err(bad()),
            };
            units.push(unit);
            i += len;
        }
        Ok(String::from_utf16_lossy(&units))
    }

    fn payload(&mut self, kind: u8, depth: usize) -> Result<Tag, String> {
        self.tags = self.tags.checked_sub(1).ok_or("Too many NBT tags")?;
        if depth > self.depth {
            return Err(format!("Tried to read NBT tag with too high complexity, depth > {}", self.depth));
        }
        Ok(match kind {
            1 => Tag::Byte(self.u8()? as i8),
            2 => Tag::Short(i16::from_be_bytes(self.array()?)),
            3 => Tag::Int(self.i32()?),
            4 => Tag::Long(i64::from_be_bytes(self.array()?)),
            5 => Tag::Float(f32::from_be_bytes(self.array()?)),
            6 => Tag::Double(f64::from_be_bytes(self.array()?)),
            7 => {
                let n = self.length()?;
                Tag::ByteArray(self.take(n)?.iter().map(|&b| b as i8).collect())
            }
            8 => Tag::String(self.string()?),
            9 => {
                let element = self.u8()?;
                let n = self.length()?;
                if element == 0 && n > 0 {
                    return Err("Missing type on ListTag".into());
                }
                let mut list = Vec::with_capacity(n.min(4096));
                for _ in 0..n {
                    // ListTag.addAndUnwrap removes exactly one wrapper. Read it
                    // normally first so it still counts against the input limits.
                    let mut tag = self.payload(element, depth + 1)?;
                    if let Tag::Compound(c) = &mut tag
                        && c.len() == 1
                        && let Some(value) = c.remove("")
                    {
                        tag = value;
                    }
                    list.push(tag);
                }
                Tag::List(list)
            }
            10 => {
                let mut c = Compound::new();
                loop {
                    let kind = self.u8()?;
                    if kind == 0 {
                        break;
                    }
                    if c.len() >= self.fields {
                        return Err("Too many compound fields".into());
                    }
                    let name = self.string()?;
                    let value = self.payload(kind, depth + 1)?;
                    c.put(name, value);
                }
                Tag::Compound(c)
            }
            11 => {
                let n = self.length()?;
                Tag::IntArray(
                    self.take(n.checked_mul(4).ok_or("NBT array too long")?)?
                        .chunks(4)
                        .map(|b| i32::from_be_bytes(b.try_into().expect("4 bytes")))
                        .collect(),
                )
            }
            12 => {
                let n = self.length()?;
                Tag::LongArray(
                    self.take(n.checked_mul(8).ok_or("NBT array too long")?)?
                        .chunks(8)
                        .map(|b| i64::from_be_bytes(b.try_into().expect("8 bytes")))
                        .collect(),
                )
            }
            _ => return Err(format!("Invalid tag id: {kind}")),
        })
    }
}

fn kind(tag: &Tag) -> u8 {
    match tag {
        Tag::Byte(_) => 1,
        Tag::Short(_) => 2,
        Tag::Int(_) => 3,
        Tag::Long(_) => 4,
        Tag::Float(_) => 5,
        Tag::Double(_) => 6,
        Tag::ByteArray(_) => 7,
        Tag::String(_) => 8,
        Tag::List(_) => 9,
        Tag::Compound(_) => 10,
        Tag::IntArray(_) => 11,
        Tag::LongArray(_) => 12,
    }
}

/// `DataOutput.writeUTF`.
fn put_string(out: &mut Vec<u8>, s: &str) {
    let mut bytes = Vec::new();
    for unit in s.encode_utf16() {
        match unit {
            0x0001..=0x007F => bytes.push(unit as u8),
            0x0000 | 0x0080..=0x07FF => bytes.extend([0xC0 | (unit >> 6) as u8, 0x80 | (unit & 0x3F) as u8]),
            _ => {
                bytes.extend([0xE0 | (unit >> 12) as u8, 0x80 | ((unit >> 6) & 0x3F) as u8, 0x80 | (unit & 0x3F) as u8])
            }
        }
    }
    bytes.truncate(usize::from(u16::MAX));
    out.extend((bytes.len() as u16).to_be_bytes());
    out.extend(bytes);
}

fn put_compound(out: &mut Vec<u8>, c: &Compound) {
    for (name, t) in c.iter() {
        out.push(kind(t));
        put_string(out, name);
        put_payload(out, t);
    }
    out.push(0);
}

/// Java 26.4.1 ListTag.write encodes mixed types as a list of compounds.
/// Each non-compound goes in a compound with the single key "". A compound
/// that already has exactly that shape needs one more wrapper.
fn put_list(out: &mut Vec<u8>, list: &[Tag]) {
    let element = match list.first().map(kind) {
        None => 0,
        Some(k) if k != 10 && list.iter().all(|t| kind(t) == k) => k,
        Some(_) => 10,
    };
    out.push(element);
    out.extend((list.len() as i32).to_be_bytes());
    for t in list {
        if element == 10 && t.as_compound().is_none_or(|c| c.len() == 1 && c.contains("")) {
            out.extend([kind(t), 0, 0]); // Tag id and zero-length name.
            put_payload(out, t);
            out.push(0);
        } else {
            put_payload(out, t);
        }
    }
}

fn put_payload(out: &mut Vec<u8>, tag: &Tag) {
    match tag {
        Tag::Byte(v) => out.push(*v as u8),
        Tag::Short(v) => out.extend(v.to_be_bytes()),
        Tag::Int(v) => out.extend(v.to_be_bytes()),
        Tag::Long(v) => out.extend(v.to_be_bytes()),
        Tag::Float(v) => out.extend(v.to_be_bytes()),
        Tag::Double(v) => out.extend(v.to_be_bytes()),
        Tag::ByteArray(v) => {
            out.extend((v.len() as i32).to_be_bytes());
            out.extend(v.iter().map(|&b| b as u8));
        }
        Tag::String(s) => put_string(out, s),
        Tag::List(list) => put_list(out, list),
        Tag::Compound(c) => put_compound(out, c),
        Tag::IntArray(v) => {
            out.extend((v.len() as i32).to_be_bytes());
            for n in v {
                out.extend(n.to_be_bytes());
            }
        }
        Tag::LongArray(v) => {
            out.extend((v.len() as i32).to_be_bytes());
            for n in v {
                out.extend(n.to_be_bytes());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_lists_match_java_26_4_1_binary_nbt() {
        let (root, _) = crate::nbt::parse_compound_prefix(r#"{x:[1,"a",{k:2b}]}"#).unwrap();
        // NbtIo.write wraps just the int and string in compounds.
        let bytes = b"\x0a\0\0\x09\0\x01x\x0a\0\0\0\x03\
                      \x03\0\0\0\0\0\x01\0\
                      \x08\0\0\0\x01a\0\
                      \x01\0\x01k\x02\0\0";
        assert_eq!(write_uncompressed(&root), bytes);
        assert_eq!(read_uncompressed(bytes).unwrap(), root);
        // Charge both wrapper compounds as well as their contents.
        assert_eq!(read_root(bytes, 8, 3, 1).unwrap(), root);
        assert_eq!(read_root(bytes, 7, 3, 1).unwrap_err(), "Too many NBT tags");
        assert!(read_root(bytes, 8, 2, 1).is_err());
        for end in 0..bytes.len() {
            assert!(read_uncompressed(&bytes[..end]).is_err(), "truncated at {end}");
        }
    }

    #[test]
    fn a_compound_that_looks_like_a_list_wrapper_survives_as_a_compound() {
        let mut inner = Compound::new();
        inner.put("", Tag::Int(3));
        let mut root = Compound::new();
        root.put("x", Tag::List(vec![Tag::Compound(inner.clone())]));
        // Java 26.4.1 writes an extra wrapper even for a homogeneous list.
        let bytes = b"\x0a\0\0\x09\0\x01x\x0a\0\0\0\x01\x0a\0\0\x03\0\0\0\0\0\x03\0\0\0";
        assert_eq!(read_uncompressed(bytes).unwrap(), root);
        assert_eq!(write_uncompressed(&root), bytes);

        // Leave empty keys alone outside lists and in multi-field compounds.
        root.put("direct", Tag::Compound(inner.clone()));
        inner.put("other", Tag::Int(4));
        root.put("mixed", Tag::List(vec![Tag::Compound(inner), Tag::Int(5)]));
        assert_eq!(read(&write_compressed(&root)).unwrap(), root);
    }

    #[test]
    fn nested_mixed_lists_round_trip_through_structure_files() {
        let (root, _) = crate::nbt::parse_compound_prefix(
            r#"{x:[{},1b,2s,3,4L,5f,6d,'\uD83D\uDE00',[B;1],[I;2],[L;3],[4,5L]],tail:7}"#,
        )
        .unwrap();
        let bytes = write_compressed(&root);
        assert_eq!(read_structure(&bytes).unwrap(), root);
        assert_eq!(read_pack_template(&bytes).unwrap(), root);
    }

    #[test]
    fn empty_and_homogeneous_lists_keep_their_wire_types() {
        let (root, _) = crate::nbt::parse_compound_prefix("{a:[],b:[1b,2b]}").unwrap();
        let bytes = b"\x0a\0\0\x09\0\x01a\0\0\0\0\0\x09\0\x01b\x01\0\0\0\x02\x01\x02\0";
        assert_eq!(write_uncompressed(&root), bytes);
        assert_eq!(read_uncompressed(bytes).unwrap(), root);
    }

    #[test]
    fn structure_block_nbt_checks_inflated_size_depth_width_and_tag_count() {
        let mut root = Compound::new();
        let mut tag = Tag::Int(0);
        for _ in 0..64 {
            tag = Tag::List(vec![tag]);
        }
        root.put("nested", tag);
        let deep = write_uncompressed(&root);
        assert!(read(&deep).is_ok());
        assert!(read_structure(&deep).is_err());
        root = Compound::new();
        for i in 0..=1024 {
            root.put(i.to_string(), Tag::Byte(1));
        }
        let wide = write_compressed(&root);
        assert!(read(&wide).is_ok());
        assert!(read_structure(&wide).is_err());
        let raw = write_uncompressed(&root);
        assert!(read_root(&raw, 1025, 64, usize::MAX).is_err());
        let mut huge = write_uncompressed(&Compound::new());
        huge.resize(STRUCTURE_BYTES + 1, 0);
        assert!(read_structure(&huge).is_err());
        assert!(read_structure(&gzip(&huge)).is_err());
    }

    #[test]
    fn a_compound_survives_gzip_and_back() {
        let mut inner = Compound::new();
        inner.put("name", Tag::string("Zoë \u{0}\u{1F600}"));
        let mut root = Compound::new();
        root.put("size", Tag::List(vec![Tag::Int(3), Tag::Int(2), Tag::Int(1)]));
        root.put("inner", Tag::Compound(inner));
        root.put("bytes", Tag::ByteArray(vec![-1, 0, 1]));
        root.put("longs", Tag::LongArray(vec![i64::MIN, 7]));
        root.put("ints", Tag::IntArray(vec![-5]));
        root.put("empty", Tag::List(Vec::new()));
        root.put("d", Tag::Double(0.25));
        root.put("f", Tag::Float(-1.5));
        root.put("s", Tag::Short(-2));
        root.put("b", Tag::Byte(3));
        root.put("l", Tag::Long(1 << 40));
        let bytes = write_compressed(&root);
        assert_eq!(read(&bytes).unwrap(), root);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let mut broken = bytes.clone();
        let n = broken.len();
        broken[n - 5] ^= 1;
        assert!(read(&broken).is_err(), "a bad CRC");
        // Both signature bytes are checked, not only the method.
        for i in 0..2 {
            let mut unsigned = bytes.clone();
            unsigned[i] ^= 1;
            assert_eq!(gunzip(&unsigned).unwrap_err(), "Not in GZIP format", "byte {i}");
        }
        assert_eq!(read(&[8, 0, 0]).unwrap_err(), "Root tag must be a named compound tag");
    }
}
