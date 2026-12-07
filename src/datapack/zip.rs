//! A data pack's `.zip` (`FilePackResources`), read with the resource
//! packs' reader ([`crate::resource_pack::zip`]): Java opens both kinds of
//! pack the same way.

use std::collections::BTreeMap;
use std::path::Path;

use crate::resource_pack::zip::Zip;

/// An archive's files by path, and the entries that couldn't be read.
pub type Entries = (BTreeMap<String, Vec<u8>>, Vec<String>);

/// Every data file in the archive at `path` by its path (directories left
/// out): those under `data/` and under the active `overlays`' `data/`
/// folders, which [`super::files::is_data`] picks. Or why the archive can't
/// be opened. Entries that can't be read are listed by name; the reader
/// logs why.
pub fn read(path: &Path, overlays: &[String]) -> Result<Entries, String> {
    let zip = Zip::open(path)?;
    let mut files = BTreeMap::new();
    let mut problems = Vec::new();
    // Nothing else is read: a pack that is both kinds keeps its resources
    // under `assets/`, and inactive overlays don't apply.
    for name in zip.names().filter(|n| super::files::is_data(n, overlays)) {
        match zip.read(name) {
            Some(data) => {
                files.insert(name.to_owned(), data);
            }
            None => problems.push(name.to_owned()),
        }
    }
    Ok((files, problems))
}

/// The archive's `pack.mcmeta`, without reading the rest.
pub fn mcmeta(path: &Path) -> Result<Option<Vec<u8>>, String> {
    Ok(Zip::open(path)?.read("pack.mcmeta"))
}

/// A stored (uncompressed) archive of `files`, for tests and fixtures.
pub fn write_stored(files: &[(&str, &[u8])]) -> Vec<u8> {
    crate::resource_pack::zip::write(files, false)
}
