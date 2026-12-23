//! v1.14 Track 9: the screenshot key, Java 26.4.1's `Screenshot.grab`. The
//! whole window, every split-screen view with it, goes to `screenshots/` in
//! the data folder as a PNG named by the local date and time
//! (`Util.getFilenameFormattedDateTime`). Reading the frame back and writing
//! the file happen on their own thread. The chat then names the file, and a
//! click on the name opens it: only files written here this session, never a
//! path from anywhere else.

use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::{Game, Gpu};
use voxelcraft::text::{ClickEvent, Style, Text};

/// Java's folder (`Screenshot.SCREENSHOT_DIR`).
const FOLDER: &str = "screenshots";
/// Files the chat can still open; older lines have long left the chat's 100.
const REMEMBERED: usize = 256;
/// Screenshots being written at once. More presses wait for one to finish.
const MOST_AT_ONCE: usize = 8;

/// The screenshots folder for options saved at `options`
/// (`<data>/saves/options.txt`).
pub(super) fn folder(options: Option<&Path>) -> Option<PathBuf> {
    options?.parent()?.parent().map(|data| data.join(FOLDER))
}

/// `Screenshot.getFile`: `<stamp>.png`, then `<stamp>_2.png` and so on. The
/// file is made here, so two screenshots in one second never meet.
fn create(folder: &Path, stamp: &str) -> std::io::Result<(std::fs::File, PathBuf)> {
    std::fs::create_dir_all(folder)?;
    let mut n = 1;
    loop {
        let name = if n == 1 { format!("{stamp}.png") } else { format!("{stamp}_{n}.png") };
        let path = folder.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((file, path)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(e),
        }
    }
}

/// Writes one screenshot; a half-written file is taken away again.
fn write(folder: &Path, stamp: &str, (w, h, pixels): (u32, u32, Vec<u8>)) -> Result<PathBuf, String> {
    let (file, path) = create(folder, stamp).map_err(|e| e.to_string())?;
    match crate::render::write_png(file, w, h, &pixels) {
        Ok(()) => Ok(path),
        Err(e) => {
            let _ = std::fs::remove_file(&path);
            Err(e.to_string())
        }
    }
}

/// `yyyy-MM-dd_HH.mm.ss` in the computer's time zone.
fn stamp(at: SystemTime) -> String {
    let local = super::title::worlds::local_seconds(at).max(0) as u64;
    super::title::recover::corrupted_stamp(UNIX_EPOCH + Duration::from_secs(local))
}

/// What a finished screenshot says: "Saved screenshot as" its name, which
/// opens it, or why there is none.
pub(super) fn line(result: &Result<PathBuf, String>) -> Text {
    match result {
        Ok(path) => {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let style = Style::default().with_underlined(true).with_click(ClickEvent::OpenFile(path.clone()));
            Text::translate("Saved screenshot as %s", &[Text::styled(&name, style)], &Style::default())
        }
        Err(reason) => Text::from(format!("Couldn't save screenshot: {reason}")),
    }
}

/// A finished screenshot's file, or why there is none.
type Written = Result<PathBuf, String>;

/// The screenshots on their way, and the files written.
pub(super) struct Shots {
    jobs: Vec<JoinHandle<()>>,
    done: (Sender<Written>, Receiver<Written>),
    written: VecDeque<PathBuf>,
}

impl Default for Shots {
    fn default() -> Self {
        Self { jobs: Vec::new(), done: channel(), written: VecDeque::new() }
    }
}

impl Drop for Shots {
    /// A screenshot taken just before leaving is still written.
    fn drop(&mut self) {
        for job in self.jobs.drain(..) {
            let _ = job.join();
        }
    }
}

impl Shots {
    /// The key was pressed: the next frame drawn is the screenshot.
    pub fn take(&mut self, renderer: &mut Gpu) {
        self.jobs.retain(|job| !job.is_finished());
        if self.jobs.len() < MOST_AT_ONCE
            && let Some(renderer) = renderer.get_mut()
        {
            renderer.request_shot();
        }
    }

    /// Once a frame: hands a drawn screenshot to its thread, and gives the
    /// results that came back.
    pub fn frame(&mut self, renderer: &mut Gpu, options: Option<&Path>) -> Vec<Written> {
        if let Some(shot) = renderer.get_mut().and_then(|r| r.take_shot()) {
            let at = SystemTime::now();
            self.write(folder(options), at, move || shot.and_then(crate::render::shot::Shot::pixels));
        }
        let mut results = Vec::new();
        while let Ok(result) = self.done.1.try_recv() {
            if let Ok(path) = &result {
                self.remember(path.clone());
            }
            results.push(result);
        }
        results
    }

    fn write(
        &mut self,
        folder: Option<PathBuf>,
        at: SystemTime,
        pixels: impl FnOnce() -> Result<(u32, u32, Vec<u8>), String> + Send + 'static,
    ) {
        let send = self.done.0.clone();
        let job = move || {
            let result = match folder {
                Some(folder) => pixels().and_then(|pixels| write(&folder, &stamp(at), pixels)),
                None => Err("this run has no data folder".to_string()),
            };
            match &result {
                Ok(path) => log::info!("Saved screenshot as {}", path.display()),
                Err(e) => log::warn!("Couldn't save screenshot: {e}"),
            }
            let _ = send.send(result);
        };
        match std::thread::Builder::new().name("screenshot".into()).spawn(job) {
            Ok(job) => self.jobs.push(job),
            Err(e) => {
                let _ = self.done.0.send(Err(e.to_string()));
            }
        }
    }

    /// F3+S: the game's own changing textures as PNGs in `folder`, each
    /// over the one from the last time.
    pub fn dump_textures(&mut self, renderer: &mut Gpu, folder: PathBuf) {
        let Some(renderer) = renderer.get_mut() else { return };
        self.jobs.retain(|job| !job.is_finished());
        if self.jobs.len() >= MOST_AT_ONCE {
            return;
        }
        let textures = renderer.dump_textures();
        self.remember(folder.clone());
        let job = move || {
            for (name, texture) in textures {
                let path = folder.join(format!("{name}.png"));
                let saved = texture.and_then(crate::render::shot::Shot::pixels).and_then(|(w, h, pixels)| {
                    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
                    crate::render::save_png(&path, w, h, &pixels)
                });
                if let Err(e) = saved {
                    log::warn!("Couldn't save the texture {name}: {e}");
                }
            }
        };
        match std::thread::Builder::new().name("textures".into()).spawn(job) {
            Ok(job) => self.jobs.push(job),
            Err(e) => log::warn!("Couldn't save the textures: {e}"),
        }
    }

    /// Lets a click on the chat open `path`, which the game has written.
    pub fn remember(&mut self, path: PathBuf) {
        if self.written.len() == REMEMBERED {
            self.written.pop_front();
        }
        self.written.push_back(path);
    }

    /// Whether the game wrote `path` this session.
    pub fn wrote(&self, path: &Path) -> bool {
        self.written.iter().any(|p| p == path)
    }
}

impl Game {
    pub(super) fn screenshots_frame(&mut self) {
        let options = self.settings_path.clone();
        for result in self.shots.frame(&mut self.renderer, options.as_deref()) {
            self.console.push(line(&result));
        }
    }

    /// A click on a file's name in the chat (`Screen.defaultHandleClickEvent`'s
    /// `OpenFile`).
    pub(super) fn open_written(&self, path: &Path) {
        if self.shots.wrote(path) {
            crate::update::install::open_url(&path.to_string_lossy());
        } else {
            log::warn!("Not opening {}: the game didn't write it", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);
    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("voxelcraft-shots-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn options(&self) -> PathBuf {
            self.0.join("saves").join("options.txt")
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn wait(shots: &mut Shots, options: &Path) -> Result<PathBuf, String> {
        for _ in 0..2000 {
            if let Some(result) = shots.frame(&mut Gpu::default(), Some(options)).pop() {
                return result;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the screenshot never finished");
    }

    /// `Screenshot.getFile`: numbered from `_2`, never over another file.
    #[test]
    fn screenshots_are_named_by_time_and_never_replace_one_another() {
        let scratch = Scratch::new("names");
        let options = scratch.options();
        let pixels = |n: u8| move || Ok((2, 1, vec![n, 20, 30, 255, 40, 50, 60, 255]));
        let mut shots = Shots::default();
        // 2026-12-22 16:05:09 UTC, in this machine's zone.
        let at = UNIX_EPOCH + Duration::from_secs(1_797_955_509);
        let mut paths = Vec::new();
        for n in 1..=3 {
            shots.write(folder(Some(&options)), at, pixels(n));
            paths.push(wait(&mut shots, &options).unwrap());
        }
        let names: Vec<_> = paths.iter().map(|p| p.file_name().unwrap().to_str().unwrap().to_owned()).collect();
        let stamp = stamp(at);
        assert_eq!(stamp.len(), "2026-12-22_16.05.09".len());
        assert_eq!(names, [format!("{stamp}.png"), format!("{stamp}_2.png"), format!("{stamp}_3.png")]);
        assert_eq!(paths[0].parent().unwrap(), scratch.0.join("screenshots"));
        for (n, path) in (1..).zip(&paths) {
            let decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).unwrap()));
            let mut reader = decoder.read_info().unwrap();
            let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
            let info = reader.next_frame(&mut pixels).unwrap();
            assert_eq!((info.width, info.height), (2, 1));
            assert_eq!(pixels, [n, 20, 30, 255, 40, 50, 60, 255]);
        }
        // The chat's line opens exactly these files.
        assert!(paths.iter().all(|p| shots.wrote(p)));
        for other in ["saves/options.txt", "screenshots/../saves/options.txt", "screenshots/other.png"] {
            assert!(!shots.wrote(&scratch.0.join(other)), "{other}");
        }
        let text = line(&Ok(paths[0].clone()));
        assert_eq!(text.as_str(), format!("Saved screenshot as {stamp}.png"));
        let style = text.style_at("Saved screenshot as ".len());
        assert_eq!(style.underlined, Some(true));
        assert_eq!(style.click.as_deref(), Some(&ClickEvent::OpenFile(paths[0].clone())));
        assert!(text.style_at(0).click.is_none(), "only the name opens it");
    }

    #[test]
    fn a_failed_screenshot_says_why() {
        let scratch = Scratch::new("failure");
        let options = scratch.options();
        let mut shots = Shots::default();
        // A file where the folder should be.
        std::fs::write(scratch.0.join("screenshots"), b"in the way").unwrap();
        shots.write(folder(Some(&options)), UNIX_EPOCH, || Ok((1, 1, vec![0; 4])));
        let failed = wait(&mut shots, &options);
        assert!(failed.is_err());
        assert!(line(&failed).starts_with("Couldn't save screenshot: "));
        assert_eq!(std::fs::read(scratch.0.join("screenshots")).unwrap(), b"in the way");
        shots.write(None, UNIX_EPOCH, || Ok((1, 1, vec![0; 4])));
        assert_eq!(wait(&mut shots, &options), Err("this run has no data folder".into()));
        shots.write(folder(Some(&options)), UNIX_EPOCH, || Err("the frame couldn't be read back".into()));
        assert_eq!(
            line(&wait(&mut shots, &options)).as_str(),
            "Couldn't save screenshot: the frame couldn't be read back"
        );
    }

    /// The last screenshot before quitting is finished, not dropped.
    #[test]
    fn leaving_waits_for_the_file() {
        let scratch = Scratch::new("leaving");
        let mut shots = Shots::default();
        shots.write(folder(Some(&scratch.options())), UNIX_EPOCH, || {
            std::thread::sleep(Duration::from_millis(50));
            Ok((1, 1, vec![7; 4]))
        });
        drop(shots);
        assert_eq!(std::fs::read_dir(scratch.0.join("screenshots")).unwrap().count(), 1);
    }
}
