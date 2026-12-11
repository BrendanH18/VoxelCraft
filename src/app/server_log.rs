//! v1.11 Track 1: a dedicated server's log
//! ([verification record](../../docs/verification/2026-12-11-v1.11-track-1-config-lifecycle.md)).
//!
//! Java 26.4's server logs through log4j2 with the `log4j2.xml` of
//! `com.mojang:logging`: each line `[HH:mm:ss] [thread/LEVEL]: message` on
//! standard output and in `logs/latest.log`, a `RollingRandomAccessFile`
//! whose `OnStartupTriggeringPolicy` and `TimeBasedTriggeringPolicy` move
//! the previous file to `logs/%d{yyyy-MM-dd}-%i.log.gz` at start and at
//! midnight. `DefaultRolloverStrategy`'s defaults apply: the index counts
//! up from 1 for each day, and past 7 the oldest of that day is deleted and
//! the rest renamed down (`fileIndex="max"`, `max="7"`).

use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// log4j's `DefaultRolloverStrategy` `max`.
const MOST_PER_DAY: u32 = 7;

/// The file Java writes to.
pub(super) const LATEST: &str = "latest.log";

/// A local day as `yyyy-MM-dd`.
fn date(day: i64) -> String {
    let (y, m, d) = crate::update::backup::civil(day);
    format!("{y:04}-{m:02}-{d:02}")
}

/// The local day a moment falls on.
fn local_day(t: SystemTime) -> i64 {
    super::title::worlds::local_seconds(t).div_euclid(86_400)
}

/// The archive `logs/latest.log` moves to for `day`
/// (`DefaultRolloverStrategy.purgeAscending`): the next index of that day,
/// or 7 once the day has 7, after deleting the first and renaming the rest
/// down. Returns the name, or why it couldn't be made room for.
pub(super) fn make_room(dir: &Path, day: i64) -> std::io::Result<PathBuf> {
    let name = |i: u32| dir.join(format!("{}-{i}.log.gz", date(day)));
    let highest = (1..=MOST_PER_DAY).rev().find(|&i| name(i).exists()).unwrap_or(0);
    if highest < MOST_PER_DAY {
        return Ok(name(highest + 1));
    }
    // The first may already be gone (removed by hand).
    match std::fs::remove_file(name(1)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    for i in 2..=MOST_PER_DAY {
        if name(i).exists() {
            std::fs::rename(name(i), name(i - 1))?;
        }
    }
    Ok(name(MOST_PER_DAY))
}

/// Moves a non-empty `latest.log` in `dir` to its gzipped archive, named
/// by the day it was last written (`OnStartupTriggeringPolicy`, whose
/// least size is one byte), or by `day` when given (the midnight roll).
pub(super) fn rotate(dir: &Path, day: Option<i64>) -> std::io::Result<Option<PathBuf>> {
    let latest = dir.join(LATEST);
    let Ok(meta) = std::fs::metadata(&latest) else { return Ok(None) };
    if meta.len() == 0 {
        return Ok(None);
    }
    let day = day.unwrap_or_else(|| local_day(meta.modified().unwrap_or_else(|_| SystemTime::now())));
    let archive = make_room(dir, day)?;
    let bytes = std::fs::read(&latest)?;
    std::fs::write(&archive, voxelcraft::nbt::binary::gzip(&bytes))?;
    std::fs::remove_file(&latest)?;
    Ok(Some(archive))
}

/// Standard output and `logs/latest.log`, the log's two appenders.
pub(super) struct Tee {
    dir: PathBuf,
    file: Option<File>,
    /// The local day the file is for: it rolls when the day changes.
    day: i64,
}

impl Tee {
    /// Rotates the last run's log and opens a new one in `dir`. Problems
    /// are on standard error: the log can't hold them yet.
    pub(super) fn open(dir: PathBuf) -> Self {
        let mut tee = Self { dir, file: None, day: local_day(SystemTime::now()) };
        if let Err(e) = std::fs::create_dir_all(&tee.dir).and_then(|()| rotate(&tee.dir, None)) {
            eprintln!("Couldn't roll over {}: {e}", tee.dir.join(LATEST).display());
        }
        tee.reopen();
        tee
    }

    fn reopen(&mut self) {
        let path = self.dir.join(LATEST);
        self.file = match File::options().create(true).append(true).open(&path) {
            Ok(file) => Some(file),
            Err(e) => {
                eprintln!("Couldn't open {}: {e}", path.display());
                None
            }
        };
    }
}

impl Write for Tee {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        {
            let mut out = std::io::stdout().lock();
            let _ = out.write_all(buf);
            let _ = out.flush();
        }
        // `TimeBasedTriggeringPolicy`: the first line of a new day rolls the
        // file over to the day it was written.
        let today = local_day(SystemTime::now());
        if today != self.day {
            self.file = None;
            if let Err(e) = rotate(&self.dir, Some(self.day)) {
                eprintln!("Couldn't roll over {}: {e}", self.dir.join(LATEST).display());
            }
            self.day = today;
            self.reopen();
        }
        if let Some(file) = &mut self.file {
            let _ = file.write_all(buf);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        if let Some(file) = &mut self.file {
            file.flush()?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-servers")
            .join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> =
            std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        names
    }

    /// `latest.log` moves to `YYYY-MM-DD-N.log.gz` named by the day it was
    /// last written, counting up for each day; an empty one stays.
    #[test]
    fn the_last_log_is_rolled_over_by_its_day() {
        let dir = folder("log-rotation");
        let latest = dir.join(LATEST);
        assert_eq!(rotate(&dir, None).unwrap(), None, "nothing to roll");
        std::fs::write(&latest, "").unwrap();
        assert_eq!(rotate(&dir, None).unwrap(), None, "an empty file stays");
        // 2026-12-10.
        let day = 20_797;
        assert_eq!(date(day), "2026-12-10");
        for n in 1..=3 {
            std::fs::write(&latest, format!("run {n}\n")).unwrap();
            let archive = rotate(&dir, Some(day)).unwrap().unwrap();
            assert_eq!(archive.file_name().unwrap().to_str().unwrap(), format!("2026-12-10-{n}.log.gz"));
            let text = voxelcraft::nbt::binary::gunzip(&std::fs::read(&archive).unwrap()).unwrap();
            assert_eq!(text, format!("run {n}\n").into_bytes());
        }
        assert!(!latest.exists());
        // By the file's own time when no day is given.
        std::fs::write(&latest, "today\n").unwrap();
        let archive = rotate(&dir, None).unwrap().unwrap();
        let today = date(local_day(SystemTime::now()));
        assert_eq!(archive.file_name().unwrap().to_str().unwrap(), format!("{today}-1.log.gz"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Past seven in a day the first is deleted and the rest move down.
    #[test]
    fn a_day_keeps_seven() {
        let dir = folder("log-seven");
        for n in 1..=7 {
            std::fs::write(dir.join(format!("2026-12-10-{n}.log.gz")), format!("{n}")).unwrap();
        }
        std::fs::write(dir.join("2026-12-09-1.log.gz"), "other day").unwrap();
        assert_eq!(make_room(&dir, 20_797).unwrap(), dir.join("2026-12-10-7.log.gz"));
        assert_eq!(std::fs::read_to_string(dir.join("2026-12-10-1.log.gz")).unwrap(), "2");
        assert!(!dir.join("2026-12-10-7.log.gz").exists());
        assert_eq!(files(&dir).len(), 7, "{:?}", files(&dir));
        assert_eq!(make_room(&dir, 20_796).unwrap(), dir.join("2026-12-09-2.log.gz"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Lines go to the file as written; a new day rolls it.
    #[test]
    fn the_tee_writes_the_file_and_rolls_at_midnight() {
        let dir = folder("log-tee");
        std::fs::write(dir.join(LATEST), "old run\n").unwrap();
        let mut tee = Tee::open(dir.clone());
        let today = date(local_day(SystemTime::now()));
        assert!(dir.join(format!("{today}-1.log.gz")).exists());
        tee.write_all(b"[12:00:00] [Server thread/INFO]: one\n").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(LATEST)).unwrap(), "[12:00:00] [Server thread/INFO]: one\n");
        tee.day -= 1;
        tee.write_all(b"two\n").unwrap();
        let yesterday = date(local_day(SystemTime::now()) - 1);
        let rolled = std::fs::read(dir.join(format!("{yesterday}-1.log.gz"))).unwrap();
        assert_eq!(voxelcraft::nbt::binary::gunzip(&rolled).unwrap(), b"[12:00:00] [Server thread/INFO]: one\n");
        assert_eq!(std::fs::read_to_string(dir.join(LATEST)).unwrap(), "two\n");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
