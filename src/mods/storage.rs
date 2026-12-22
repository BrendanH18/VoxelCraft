//! A mod's saved data: JSON values by key, kept in `<world>/mods/<id>.json`
//! and written with the world. A file that can't be read is never written
//! over: the mod isn't started in that world, and the file stays.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::Value;

use super::limits;
use crate::world::storage::{create_replacing, is_link};

/// The world folder the files are in.
pub const DIR: &str = "mods";

/// One mod's values. The client half has one too, which is never saved.
#[derive(Debug, Default)]
pub struct Storage {
    file: Option<PathBuf>,
    /// Each value with the bytes it and its key take in the file.
    values: BTreeMap<String, (Value, usize)>,
    bytes: usize,
    revision: u64,
    /// The newest revision on disk, set by whichever thread wrote it.
    written: Arc<AtomicU64>,
}

/// The length of `value` as JSON.
pub(super) fn json_len(value: &Value) -> usize {
    struct Count(usize);
    impl Write for Count {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0 += bytes.len();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut count = Count(0);
    let _ = serde_json::to_writer(&mut count, value);
    count.0
}

impl Storage {
    /// Reads the storage of mod `id` in the world at `world`.
    pub fn open(world: &Path, id: &str) -> Result<Storage, String> {
        let dir = world.join(DIR);
        let file = dir.join(format!("{id}.json"));
        if is_link(&dir) || is_link(&file) {
            return Err("its saved data is a symbolic link".into());
        }
        let mut storage = Storage { file: Some(file.clone()), ..Storage::default() };
        let mut text = String::new();
        let most = 2 * limits::STORAGE_BYTES as u64;
        match fs::File::open(&file) {
            Ok(f) => match f.take(most + 1).read_to_string(&mut text) {
                Ok(n) if n as u64 > most => return Err("its saved data is too large".into()),
                Ok(_) => {}
                Err(e) => return Err(format!("its saved data can't be read: {e}")),
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(storage),
            Err(e) => return Err(format!("its saved data can't be read: {e}")),
        }
        let Ok(Value::Object(values)) = serde_json::from_str(&text) else {
            return Err(format!("its saved data ({}) is damaged", file.display()));
        };
        for (key, value) in values {
            storage.set(&key, value).map_err(|e| format!("its saved data can't be used: {e}"))?;
        }
        storage.revision = 0;
        Ok(storage)
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.values.get(key).map(|(v, _)| v)
    }

    /// Stores `value`, or says why it can't.
    pub fn set(&mut self, key: &str, value: Value) -> Result<(), String> {
        if key.is_empty() || key.len() > limits::STORAGE_KEY_BYTES || key.chars().any(char::is_control) {
            return Err(format!("a key must be 1 to {} bytes of plain text", limits::STORAGE_KEY_BYTES));
        }
        // With the colon and the comma.
        let size = json_len(&Value::from(key)) + json_len(&value) + 2;
        let old = self.values.get(key).map(|(_, size)| *size);
        if self.bytes - old.unwrap_or(0) + size > limits::STORAGE_BYTES {
            return Err(format!("the mod's storage is full ({} MiB)", limits::STORAGE_BYTES >> 20));
        }
        if old.is_none() && self.values.len() >= limits::STORAGE_KEYS {
            return Err(format!("the mod's storage has {} keys already", limits::STORAGE_KEYS));
        }
        self.bytes = self.bytes - old.unwrap_or(0) + size;
        self.values.insert(key.to_owned(), (value, size));
        self.revision += 1;
        Ok(())
    }

    /// Whether `key` was there.
    pub fn delete(&mut self, key: &str) -> bool {
        let Some((_, size)) = self.values.remove(key) else { return false };
        self.bytes -= size;
        self.revision += 1;
        true
    }

    /// How many keys there are.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn keys<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = &'a str> {
        self.values.keys().map(String::as_str).filter(move |k| k.starts_with(prefix))
    }

    /// What has to be written since the last save that reached the disk.
    pub(super) fn unsaved(&self) -> Option<Unsaved> {
        let file = self.file.clone()?;
        if self.revision == self.written.load(Ordering::Acquire) {
            return None;
        }
        let values: BTreeMap<&str, &Value> = self.values.iter().map(|(k, (v, _))| (k.as_str(), v)).collect();
        let text = serde_json::to_vec(&values).ok()?;
        Some(Unsaved { file, text, revision: self.revision, written: self.written.clone() })
    }
}

#[derive(Debug)]
pub(super) struct Unsaved {
    file: PathBuf,
    text: Vec<u8>,
    revision: u64,
    written: Arc<AtomicU64>,
}

/// The mods' changed data at one save, for the thread that writes the world.
#[derive(Debug, Default)]
pub struct Save(pub(super) Vec<Unsaved>);

impl Save {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Writes each file beside the old one and moves it into place. What
    /// fails keeps nothing else from being written, and is tried again at
    /// the next save. The error is the first one's.
    pub fn write(&self) -> io::Result<()> {
        let mut result = Ok(());
        for one in &self.0 {
            let written = one.write().map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", one.file.display())));
            result = result.and(written);
        }
        result
    }
}

impl Unsaved {
    fn write(&self) -> io::Result<()> {
        let Some(dir) = self.file.parent() else { return Ok(()) };
        if is_link(dir) {
            return Err(io::Error::other("the folder is a symbolic link, so nothing is saved through it"));
        }
        fs::create_dir_all(dir)?;
        let tmp = self.file.with_extension("json.tmp");
        create_replacing(&tmp)?.write_all(&self.text)?;
        fs::rename(&tmp, &self.file)?;
        self.written.fetch_max(self.revision, Ordering::AcqRel);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn world(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vc-mod-storage-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn save(s: &Storage) -> Save {
        Save(s.unsaved().into_iter().collect())
    }

    #[test]
    fn a_file_that_cant_be_written_keeps_no_other_from_it() {
        let world = world("stuck");
        let [mut stuck, mut fine] = ["stuck", "fine"].map(|id| Storage::open(&world, id).unwrap());
        stuck.set("a", json!(1)).unwrap();
        fine.set("a", json!(2)).unwrap();
        let both = Save([&stuck, &fine].into_iter().filter_map(Storage::unsaved).collect());
        let blocker = world.join("mods/stuck.json.tmp");
        fs::create_dir_all(blocker.join("full")).unwrap();
        assert!(both.write().unwrap_err().to_string().contains("stuck.json"));
        assert_eq!(Storage::open(&world, "fine").unwrap().get("a"), Some(&json!(2)));
        assert!(save(&fine).is_empty() && !save(&stuck).is_empty(), "the next save tries it again");
        fs::remove_dir_all(blocker).unwrap();
        save(&stuck).write().unwrap();
        assert_eq!(Storage::open(&world, "stuck").unwrap().get("a"), Some(&json!(1)));
        fs::remove_dir_all(world).unwrap();
    }

    #[test]
    fn values_come_back_and_only_changes_are_written() {
        let world = world("round");
        let mut s = Storage::open(&world, "some_mod").unwrap();
        assert!(save(&s).is_empty() && !world.join(DIR).exists(), "nothing stored writes nothing");
        s.set("a", json!({"n": [1, 2.5, null, "ü"]})).unwrap();
        s.set("b", json!(1)).unwrap();
        assert!(s.delete("b") && !s.delete("b"));
        save(&s).write().unwrap();
        assert!(save(&s).is_empty(), "saved once");
        let mut again = Storage::open(&world, "some_mod").unwrap();
        assert_eq!(again.get("a"), Some(&json!({"n": [1, 2.5, null, "ü"]})));
        assert_eq!(again.keys("").collect::<Vec<_>>(), ["a"]);
        assert!(save(&again).is_empty(), "what was read is what is on disk");
        assert_eq!(again.bytes, fs::read(world.join("mods/some_mod.json")).unwrap().len() - 1);
        // Emptied storage is written too, or the old values would return.
        again.delete("a");
        save(&again).write().unwrap();
        assert!(Storage::open(&world, "some_mod").unwrap().get("a").is_none());
        fs::remove_dir_all(world).unwrap();
    }

    #[test]
    fn a_failed_write_is_tried_again() {
        let world = world("retry");
        let mut s = Storage::open(&world, "m1").unwrap();
        s.set("a", json!(1)).unwrap();
        // A file where the folder should be.
        fs::write(world.join(DIR), "x").unwrap();
        assert!(save(&s).write().is_err());
        fs::remove_file(world.join(DIR)).unwrap();
        save(&s).write().unwrap();
        assert_eq!(Storage::open(&world, "m1").unwrap().get("a"), Some(&json!(1)));
        fs::remove_dir_all(world).unwrap();
    }

    #[test]
    fn limits_hold_and_a_refused_value_changes_nothing() {
        let mut s = Storage::default();
        s.set("k", json!("old")).unwrap();
        assert!(s.set("k", json!("x".repeat(limits::STORAGE_BYTES))).unwrap_err().contains("full"));
        assert_eq!(s.get("k"), Some(&json!("old")));
        for key in ["", "a\nb", &"k".repeat(257)] {
            assert!(s.set(key, json!(1)).is_err(), "{key:?}");
        }
        for i in 0.. {
            if s.set(&format!("key{i}"), json!("y".repeat(100_000))).is_err() {
                assert_eq!(i, 41, "4 MiB of 100 KB values");
                break;
            }
        }
        assert!(s.bytes <= limits::STORAGE_BYTES);
    }

    #[test]
    fn damaged_or_linked_data_is_refused_and_kept() {
        let world = world("damage");
        fs::create_dir_all(world.join(DIR)).unwrap();
        let file = world.join("mods/m1.json");
        for text in ["{\"a\":", "[]", "\u{0}"] {
            fs::write(&file, text).unwrap();
            assert!(Storage::open(&world, "m1").unwrap_err().contains("damaged"), "{text:?}");
            assert_eq!(fs::read_to_string(&file).unwrap(), text);
        }
        #[cfg(unix)]
        {
            let outside = world.join("outside.json");
            fs::write(&outside, "{\"secret\":1}").unwrap();
            fs::remove_file(&file).unwrap();
            std::os::unix::fs::symlink(&outside, &file).unwrap();
            assert!(Storage::open(&world, "m1").unwrap_err().contains("symbolic link"));
        }
        fs::remove_dir_all(world).unwrap();
    }
}
