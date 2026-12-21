//! A data pack's `.zip` (`FilePackResources`), read with the resource
//! packs' reader ([`crate::resource_pack::zip`]): Java opens both kinds of
//! pack the same way.

use std::collections::BTreeMap;
use std::path::Path;

use crate::resource_pack::zip::Zip;

/// The most a data pack's data files may inflate to together, so a hostile
/// archive of many large entries can't exhaust memory (vanilla's whole data
/// pack is a few tens of MiB).
pub const MAX_PACK: usize = 256 << 20;

/// An archive's files by path, and the entries that couldn't be read.
pub type Entries = (BTreeMap<String, Vec<u8>>, Vec<String>);

/// Every data file in the archive at `path` by its path (directories left
/// out): those under `data/` and under the active `overlays`' `data/`
/// folders, which [`super::files::is_data`] picks. Or why the archive can't
/// be opened, or why it's too large: its data files may inflate to at most
/// [`MAX_PACK`] together. Entries that can't be read are listed by name;
/// the reader logs why.
pub fn read(path: &Path, overlays: &[String]) -> Result<Entries, String> {
    let zip = Zip::open(path)?;
    // Nothing else is read: a pack that is both kinds keeps its resources
    // under `assets/`, and inactive overlays don't apply.
    let names: Vec<&str> = zip.names().filter(|n| super::files::is_data(n, overlays)).collect();
    // An entry is read only if it inflates to the size its directory gives,
    // so the sizes bound what reading them all takes, before any is read.
    let total = names.iter().try_fold(0usize, |sum, n| sum.checked_add(zip.size(n).unwrap_or(0)));
    if total.is_none_or(|t| t > MAX_PACK) {
        return Err(format!("data files inflate to more than {} MiB", MAX_PACK >> 20));
    }
    let mut files = BTreeMap::new();
    let mut problems = Vec::new();
    let mut budget = MAX_PACK;
    for name in names {
        match zip.read_data(name, budget) {
            Some(data) => {
                budget -= data.len();
                files.insert(name.to_owned(), data);
            }
            None => problems.push(name.to_owned()),
        }
    }
    Ok((files, problems))
}

/// The archive's `pack.mcmeta`, without reading the rest.
pub fn mcmeta(path: &Path) -> Result<Option<Vec<u8>>, String> {
    Ok(Zip::open(path)?.read_data("pack.mcmeta", MAX_PACK))
}

/// A stored (uncompressed) archive of `files`, for tests and fixtures.
pub fn write_stored(files: &[(&str, &[u8])]) -> Vec<u8> {
    crate::resource_pack::zip::write(files, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn data_files_past_the_pack_cap_are_not_inflated() {
        let dir = std::env::temp_dir().join(format!("vc-datapack-zip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // 20 entries of 16 MiB of zeros: a small archive that would inflate
        // to 320 MiB.
        let zeros = vec![0u8; 16 << 20];
        let names: Vec<String> = (0..20).map(|i| format!("data/a/b{i}.json")).collect();
        let mut files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), zeros.as_slice())).collect();
        files.push(("pack.mcmeta", b"{}"));
        let bomb = dir.join("bomb.zip");
        std::fs::write(&bomb, crate::resource_pack::zip::write(&files, true)).unwrap();
        assert!(std::fs::metadata(&bomb).unwrap().len() < 1 << 20);
        assert!(read(&bomb, &[]).is_err());
        // The same entries under the cap are read.
        let small = dir.join("small.zip");
        std::fs::write(&small, crate::resource_pack::zip::write(&files[..4], true)).unwrap();
        let (got, problems) = read(&small, &[]).unwrap();
        assert_eq!((got.len(), problems.len()), (4, 0));
        assert!(got.values().all(|d| d.len() == 16 << 20));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
