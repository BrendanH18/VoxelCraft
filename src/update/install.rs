//! Installing a verified package.
//!
//! - **Windows:** the game copies its installed files aside (the rollback
//!   copy), starts a watcher (a copy of this binary, run with
//!   `--finish-update-windows`) and exits. The watcher runs the downloaded
//!   Inno Setup installer silently, which waits for the game to close and
//!   upgrades the installation in place (rolling itself back if it fails),
//!   then starts the new version. If it doesn't report that it started, the
//!   watcher copies the old files back and reopens the old version, as the
//!   Mac watcher does (v1.0 R17).
//! - **Mac:** the new app is copied out of the disk image beside the
//!   installed one and checked. After the game exits, a watcher (this
//!   binary, run with `--finish-update`) swaps the two apps atomically and
//!   starts the new one. The old app is deleted once the new version reports
//!   that it started; otherwise the watcher swaps them back and reopens the
//!   old version.
//!
//! Other builds (source builds, Linux, a Mac app run from the disk image)
//! can't replace themselves; the game points the player at the release page.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use super::version::Version;

/// The package this build installs, if it's an official build's platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Package {
    Windows,
    Mac,
}

impl Package {
    pub fn for_this_build() -> Option<Self> {
        if cfg!(all(windows, target_arch = "x86_64")) {
            Some(Package::Windows)
        } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            Some(Package::Mac)
        } else {
            None
        }
    }

    /// The release download's name, as the packaging scripts write it.
    pub fn asset_name(self, version: Version) -> String {
        match self {
            Package::Windows => format!("VoxelCraft-{version}-windows-x64-Setup.exe"),
            Package::Mac => format!("VoxelCraft-{version}-macos-apple-silicon.dmg"),
        }
    }
}

/// Where the running game is installed, when it can update itself.
#[derive(Clone, Debug)]
pub enum Install {
    /// An Inno Setup installation directory.
    Windows,
    /// The `.app` bundle, in a folder the player can write to.
    Mac { bundle: PathBuf },
}

/// How this copy can be updated, or why it can't update itself.
pub fn detect() -> Result<Install, String> {
    let manual = "This copy of VoxelCraft can't update itself";
    let exe = std::env::current_exe().map_err(|_| manual.to_string())?;
    match Package::for_this_build() {
        Some(Package::Windows) => {
            // The installer puts its uninstaller beside the game.
            let dir = exe.parent().ok_or(manual)?;
            if dir.join("unins000.exe").exists() {
                Ok(Install::Windows)
            } else {
                Err(format!("{manual}: it wasn't installed with the VoxelCraft installer"))
            }
        }
        Some(Package::Mac) => {
            let bundle = exe.ancestors().nth(3).ok_or(manual)?;
            let plist = std::fs::read_to_string(bundle.join("Contents/Info.plist")).unwrap_or_default();
            if bundle.extension().is_none_or(|e| e != "app") || !plist.contains("io.github.brendanh18.voxelcraft") {
                return Err(format!("{manual}: it isn't the VoxelCraft app"));
            }
            let path = bundle.to_string_lossy();
            if path.starts_with("/Volumes/") || path.contains("/AppTranslocation/") {
                return Err(format!("{manual} while it runs from the disk image. Move it to Applications first"));
            }
            let parent = bundle.parent().ok_or(manual)?;
            let probe = parent.join(format!(".voxelcraft-write-test-{}", std::process::id()));
            if std::fs::write(&probe, b"").is_err() {
                return Err(format!("{manual}: you can't change files in {}", parent.display()));
            }
            let _ = std::fs::remove_file(probe);
            Ok(Install::Mac { bundle: bundle.to_path_buf() })
        }
        None => Err(format!("{manual}: updates are installed only on Windows and Apple Silicon Macs")),
    }
}

impl Install {
    /// The update locks' files, always taken in this order: the data
    /// folder's (`updates`, holding its downloads), and for a Mac app also
    /// one beside it (the staged and rollback app, whatever the data folder).
    pub fn lock_paths(&self, updates: &Path) -> Vec<PathBuf> {
        match self {
            Install::Mac { bundle } => {
                vec![updates.join("update.lock"), bundle.with_file_name(".VoxelCraft-update.lock")]
            }
            Install::Windows => vec![updates.join("update.lock")],
        }
    }
}

/// A verified package, ready to install once the game exits.
#[derive(Debug)]
pub enum Prepared {
    Windows { installer: PathBuf },
    Mac { staged: PathBuf, bundle: PathBuf },
}

/// Gets a verified download ready to install: on a Mac, copies the new app
/// out of the disk image beside the installed one and checks it.
pub fn prepare(install: &Install, package: &Path, version: Version, work: &Path) -> Result<Prepared, String> {
    match install {
        Install::Windows => Ok(Prepared::Windows { installer: package.to_path_buf() }),
        Install::Mac { bundle } => {
            let staged = staged_path(bundle);
            let _ = std::fs::remove_dir_all(&staged);
            let mount = work.join("mount");
            let _ = std::fs::create_dir_all(&mount);
            run(Command::new("/usr/bin/hdiutil")
                .args(["attach", "-nobrowse", "-readonly", "-noautoopen", "-mountpoint"])
                .arg(&mount)
                .arg(package))?;
            let copied = run(Command::new("/usr/bin/ditto").arg(mount.join("VoxelCraft.app")).arg(&staged));
            let _ = run(Command::new("/usr/bin/hdiutil").arg("detach").arg(&mount).arg("-force"));
            let checked = copied
                .and_then(|()| {
                    run(Command::new("/usr/bin/codesign").args(["--verify", "--deep", "--strict"]).arg(&staged))
                })
                .and_then(|()| {
                    let out = Command::new("/usr/bin/plutil")
                        .args(["-extract", "CFBundleShortVersionString", "raw", "-o", "-"])
                        .arg(staged.join("Contents/Info.plist"))
                        .output()
                        .map_err(|e| e.to_string())?;
                    let found = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if found == version.to_string() {
                        Ok(())
                    } else {
                        Err(format!("the downloaded app is version {found:?}, not {version}"))
                    }
                });
            if let Err(e) = checked {
                let _ = std::fs::remove_dir_all(&staged);
                return Err(e);
            }
            Ok(Prepared::Mac { staged, bundle: bundle.clone() })
        }
    }
}

/// The new app's place beside the installed one while updating.
fn staged_path(bundle: &Path) -> PathBuf {
    bundle.with_file_name(".VoxelCraft-update.app")
}

impl Prepared {
    /// Throws away a prepared update that won't be installed.
    pub fn discard(&self) {
        if let Prepared::Mac { staged, .. } = self {
            let _ = std::fs::remove_dir_all(staged);
        }
    }
}

/// Starts the installer or the Mac watcher, which reopens the game with
/// `restart_args`. The Mac watcher inherits `locks`, the held update locks.
/// The caller must exit promptly.
pub fn launch(
    prepared: &Prepared,
    updates: &Path,
    version: Version,
    restart_args: &[OsString],
    locks: &[std::fs::File],
) -> Result<(), String> {
    match prepared {
        Prepared::Windows { installer } => {
            let _ = locks;
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let app = exe.parent().ok_or("the game's folder is unknown")?;
            // v1.0 R17: the old version's files, restored if the new one
            // doesn't start.
            copy_files(app, &rollback_dir(updates, version))
                .map_err(|e| format!("could not keep a copy of this version: {e}"))?;
            // The watcher runs from a copy, since the installer replaces the
            // game's own executable.
            let watcher = updates.join(WINDOWS_WATCHER);
            std::fs::copy(&exe, &watcher).map_err(|e| format!("could not start the update: {e}"))?;
            Command::new(&watcher)
                .arg(FINISH_WINDOWS)
                .arg(std::process::id().to_string())
                .arg(installer)
                .arg(app)
                .arg(updates)
                .arg(version.to_string())
                .args(restart_args)
                .current_dir(updates)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .map(drop)
                .map_err(|e| format!("could not start the update: {e}"))
        }
        #[cfg(target_os = "macos")]
        Prepared::Mac { staged, bundle } => {
            use std::os::fd::AsRawFd;
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            // The watcher inherits the locked files, so the locks never lapse
            // between the game exiting and the watcher taking over.
            let fds: Vec<i32> = locks.iter().map(|l| l.as_raw_fd()).collect();
            if fds.is_empty() || !fds.iter().all(|&fd| set_inherited(fd, true)) {
                fds.iter().for_each(|&fd| _ = set_inherited(fd, false));
                return Err("could not hand the update lock to the installer".into());
            }
            let fd_list = fds.iter().map(i32::to_string).collect::<Vec<_>>().join(",");
            let spawned = Command::new(exe)
                .arg("--finish-update")
                .arg(std::process::id().to_string())
                .arg(staged)
                .arg(bundle)
                .arg(updates)
                .arg(version.to_string())
                .arg(fd_list)
                .args(restart_args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            fds.iter().for_each(|&fd| _ = set_inherited(fd, false));
            spawned.map(drop).map_err(|e| format!("could not start the update: {e}"))
        }
        #[cfg(not(target_os = "macos"))]
        Prepared::Mac { bundle, .. } => {
            let _ = (updates, version, locks);
            Err(format!("{} can only be updated on a Mac", bundle.display()))
        }
    }
}

/// The Windows watcher's first argument.
pub const FINISH_WINDOWS: &str = "--finish-update-windows";
/// The Windows watcher's copy of the game, in the `updates` folder.
const WINDOWS_WATCHER: &str = "update-watcher.exe";
/// The game's executable in its installation folder.
const WINDOWS_GAME: &str = "voxelcraft.exe";

/// Where the Windows rollback copy of the installed files goes, inside the
/// version's download folder (removed once the new version has started).
fn rollback_dir(updates: &Path, version: Version) -> PathBuf {
    updates.join(version.to_string()).join("rollback")
}

/// Copies every file directly in `from` (not its folders) into `to`, which
/// is emptied first. The installation folder holds only files.
fn copy_files(from: &Path, to: &Path) -> std::io::Result<()> {
    let _ = std::fs::remove_dir_all(to);
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            std::fs::copy(entry.path(), to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

/// Copies the rollback files back over the installation, each over its
/// new version.
fn restore_files(from: &Path, to: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            std::fs::copy(entry.path(), to.join(entry.file_name()))?;
        }
    }
    Ok(())
}

/// What the Windows watcher was asked to do.
#[derive(Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct WindowsFinish {
    /// The game that started the watcher, which the installer waits for.
    pub pid: u32,
    pub installer: PathBuf,
    /// The installation folder.
    pub app: PathBuf,
    pub updates: PathBuf,
    pub version: Version,
    /// `--data-dir` and `--update-source`, for the game it reopens.
    pub game_args: Vec<OsString>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl WindowsFinish {
    /// `<pid> <installer> <app> <updates> <version> [game arguments...]`.
    pub fn parse(args: &[OsString]) -> Option<Self> {
        let [pid, installer, app, updates, version, game_args @ ..] = args else { return None };
        Some(Self {
            pid: pid.to_str()?.parse().ok()?,
            installer: installer.into(),
            app: app.into(),
            updates: updates.into(),
            version: Version::parse(version.to_str()?)?,
            game_args: game_args.to_vec(),
        })
    }
}

/// `--finish-update-windows ...`: the Windows watcher. Returns the exit code.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn finish_windows(args: &[OsString]) -> i32 {
    match WindowsFinish::parse(args) {
        Some(job) => job.run(std::time::Duration::from_secs(60), std::time::Duration::from_secs(120)),
        None => 2,
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
impl WindowsFinish {
    /// Takes the update lock once the game has let it go (it exits right
    /// after starting the watcher; `lock_wait` bounds the wait), runs the
    /// installer and waits for it, starts the new version and gives it
    /// `start_wait` to report that it started (`after_start`'s marker,
    /// the Mac watcher's too). Otherwise the old files go back and the old
    /// version reopens, which says the update didn't finish.
    pub fn run(&self, lock_wait: std::time::Duration, start_wait: std::time::Duration) -> i32 {
        use std::io::Write;
        use std::time::Instant;
        let mut log = std::fs::OpenOptions::new().create(true).append(true).open(self.updates.join("update.log")).ok();
        let mut note = |msg: &str| {
            if let Some(f) = log.as_mut() {
                let _ = writeln!(f, "{msg}");
            }
        };
        let game = || {
            let mut command = Command::new(self.app.join(WINDOWS_GAME));
            command.args(&self.game_args).current_dir(&self.app).stdin(Stdio::null());
            command
        };
        let rollback = rollback_dir(&self.updates, self.version);
        let started = super::started_marker(&self.updates, self.version);
        let _ = std::fs::remove_file(&started);
        // The game holds the lock until it exits.
        let deadline = Instant::now() + lock_wait;
        let lock = loop {
            match super::lock_file(&self.updates.join("update.lock")) {
                Ok(lock) => break lock,
                Err(_) if Instant::now() < deadline => std::thread::sleep(std::time::Duration::from_millis(100)),
                Err(e) => {
                    note(&format!("the game didn't let go of the update ({e}); leaving the installed version"));
                    return 1;
                }
            }
        };
        note(&format!("installing {}", self.version));
        let installed = Command::new(&self.installer)
            .args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/UPDATE=1", "/WATCHED=1"])
            .arg(format!("/WAITPID={}", self.pid))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        match installed {
            Ok(status) if status.success() => {}
            other => {
                // Inno Setup rolls back an install that fails.
                note(&format!("the installer failed ({other:?}); reopening the installed version"));
                let _ = std::fs::remove_dir_all(&rollback);
                drop(lock);
                let _ = game().spawn();
                return 1;
            }
        }
        note(&format!("installed {}; starting it", self.version));
        let mut child = match game().spawn() {
            Ok(child) => Some(child),
            Err(e) => {
                note(&format!("could not start the new version: {e}"));
                None
            }
        };
        let deadline = Instant::now() + start_wait;
        let ok = loop {
            if started.exists() {
                break true;
            }
            let exited = child.as_mut().is_none_or(|c| c.try_wait().ok().flatten().is_some());
            if exited || Instant::now() > deadline {
                break false;
            }
            std::thread::sleep(std::time::Duration::from_millis(200));
        };
        if ok {
            note("the new version started; removing the old copy");
            let _ = std::fs::remove_file(&started);
            let _ = std::fs::remove_dir_all(&rollback);
            return 0;
        }
        note("the new version didn't start; restoring the previous version");
        if let Some(mut c) = child {
            let _ = c.kill();
            let _ = c.wait();
        }
        match restore_files(&rollback, &self.app) {
            Ok(()) => {
                let _ = std::fs::remove_dir_all(&rollback);
            }
            Err(e) => note(&format!("could not restore the previous version: {e}")),
        }
        // Unlocked first, so the reopened game reports the failed update.
        drop(lock);
        let _ = game().spawn();
        1
    }
}

/// Opens a web page in the player's browser.
pub fn open_url(url: &str) {
    let result = if cfg!(target_os = "macos") {
        Command::new("/usr/bin/open").arg(url).spawn()
    } else if cfg!(windows) {
        Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn()
    } else {
        Command::new("xdg-open").arg(url).spawn()
    };
    if let Err(e) = result {
        log::warn!("could not open {url}: {e}");
    }
}

fn run(command: &mut Command) -> Result<(), String> {
    let out = command.stdin(Stdio::null()).output().map_err(|e| format!("could not run {command:?}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        let program = command.get_program().to_string_lossy().rsplit('/').next().unwrap_or_default().to_string();
        Err(format!("{program} failed: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// `--finish-update <pid> <staged> <bundle> <updates> <version> <lock fds>
/// [game arguments...]`: the Mac watcher, holding the update locks it
/// inherited (comma-separated descriptors). Returns the process exit code.
#[cfg(target_os = "macos")]
pub fn finish_mac(args: &[String]) -> i32 {
    use std::io::Write;
    use std::time::{Duration, Instant};

    let [pid, staged, bundle, updates, version, fds, game_args @ ..] = args else { return 2 };
    let fds: Option<Vec<i32>> = fds.split(',').map(|fd| fd.parse().ok()).collect();
    let (Ok(pid), Some(version), Some(fds)) = (pid.parse::<i32>(), Version::parse(version), fds) else {
        return 2;
    };
    // Own the inherited locks (released when this returns), and keep the
    // game we start from inheriting them.
    if !fds.iter().all(|&fd| set_inherited(fd, false)) {
        return 2;
    }
    use std::os::fd::FromRawFd;
    // SAFETY: the game passed us these descriptors, open and locked, and
    // nothing else in this process uses them.
    let locks: Vec<std::fs::File> = fds.into_iter().map(|fd| unsafe { std::fs::File::from_raw_fd(fd) }).collect();
    let (staged, bundle, updates) = (PathBuf::from(staged), PathBuf::from(bundle), PathBuf::from(updates));
    let mut log = std::fs::OpenOptions::new().create(true).append(true).open(updates.join("update.log")).ok();
    let mut note = |msg: &str| {
        if let Some(f) = log.as_mut() {
            let _ = writeln!(f, "{msg}");
        }
    };
    let executable = |app: &Path| app.join("Contents/MacOS/voxelcraft");
    let game = |app: &Path| {
        let mut command = Command::new(executable(app));
        command.args(game_args).stdin(Stdio::null());
        command
    };
    let started = super::started_marker(&updates, version);
    let _ = std::fs::remove_file(&started);

    // Wait for the game to exit (it does so right after starting us).
    let deadline = Instant::now() + Duration::from_secs(60);
    while alive(pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    if alive(pid) {
        // Never swap the app under a running game; the staged copy waits for
        // the next update to replace it.
        note("the game didn't exit; leaving the installed app as it is");
        return 1;
    }
    if let Err(e) = swap(&staged, &bundle) {
        note(&format!("could not swap in the new app: {e}"));
        let _ = std::fs::remove_dir_all(&staged);
        // Unlocked first, so the reopened game reports the failed update.
        drop(locks);
        let _ = game(&bundle).spawn();
        return 1;
    }
    // `bundle` is now the new version, `staged` the old one.
    note(&format!("installed {version}; starting it"));
    let mut child = match game(&bundle).spawn() {
        Ok(child) => Some(child),
        Err(e) => {
            note(&format!("could not start the new version: {e}"));
            None
        }
    };
    let deadline = Instant::now() + Duration::from_secs(120);
    let ok = loop {
        if started.exists() {
            break true;
        }
        let exited = child.as_mut().is_none_or(|c| c.try_wait().ok().flatten().is_some());
        if exited || Instant::now() > deadline {
            break false;
        }
        std::thread::sleep(Duration::from_millis(200));
    };
    if ok {
        note("the new version started; removing the old app");
        let _ = std::fs::remove_file(&started);
        let _ = std::fs::remove_dir_all(&staged);
        drop(locks);
        return 0;
    }
    note("the new version didn't start; restoring the previous app");
    if let Some(mut c) = child {
        let _ = c.kill();
        let _ = c.wait();
    }
    match swap(&staged, &bundle) {
        Ok(()) => {
            let _ = std::fs::remove_dir_all(&staged);
        }
        Err(e) => note(&format!("could not restore the previous app: {e}")),
    }
    // Unlocked first, so the reopened game reports the failed update.
    drop(locks);
    let _ = game(&bundle).spawn();
    1
}

/// Exchanges two paths in one step (`renamex_np` with `RENAME_SWAP`), so
/// the install location always holds a complete app.
#[cfg(target_os = "macos")]
fn swap(a: &Path, b: &Path) -> std::io::Result<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    unsafe extern "C" {
        fn renamex_np(from: *const std::ffi::c_char, to: *const std::ffi::c_char, flags: u32) -> i32;
    }
    const RENAME_SWAP: u32 = 0x2;
    let a = CString::new(a.as_os_str().as_bytes())?;
    let b = CString::new(b.as_os_str().as_bytes())?;
    // SAFETY: both arguments are valid NUL-terminated paths for the call.
    if unsafe { renamex_np(a.as_ptr(), b.as_ptr(), RENAME_SWAP) } == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

/// Whether child processes inherit `fd` (clears or sets close-on-exec).
#[cfg(target_os = "macos")]
fn set_inherited(fd: i32, inherited: bool) -> bool {
    unsafe extern "C" {
        fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    }
    const F_SETFD: i32 = 2;
    const FD_CLOEXEC: i32 = 1;
    // SAFETY: F_SETFD only changes the descriptor's flags; an invalid one fails.
    unsafe { fcntl(fd, F_SETFD, if inherited { 0 } else { FD_CLOEXEC }) != -1 }
}

#[cfg(target_os = "macos")]
fn alive(pid: i32) -> bool {
    unsafe extern "C" {
        fn kill(pid: i32, sig: i32) -> i32;
    }
    // SAFETY: signal 0 only checks that the process exists.
    unsafe { kill(pid, 0) == 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_match_the_packaging_scripts() {
        let v = Version(0, 11, 0);
        assert_eq!(Package::Windows.asset_name(v), "VoxelCraft-0.11.0-windows-x64-Setup.exe");
        assert_eq!(Package::Mac.asset_name(v), "VoxelCraft-0.11.0-macos-apple-silicon.dmg");
        assert_eq!(
            staged_path(Path::new("/Applications/VoxelCraft.app")),
            Path::new("/Applications/.VoxelCraft-update.app")
        );
    }

    /// v1.0 R17 (UX-04b): the Windows watcher, with shell scripts standing
    /// in for the installer and both versions of the game.
    #[cfg(unix)]
    mod windows_watcher {
        use super::*;
        use std::os::unix::fs::PermissionsExt;
        use std::time::{Duration, Instant};

        struct Setup {
            dir: PathBuf,
            job: WindowsFinish,
        }

        /// A shell writes the file: were it open here, a process that another
        /// test starts just then would hold it open too, and Linux doesn't
        /// run a file somebody can still write to (`ETXTBSY`).
        fn script(path: &Path, body: &str) {
            let text = format!("#!/bin/sh\n{body}\n");
            let write = ["-c", "printf %s \"$1\" > \"$0\""];
            assert!(Command::new("sh").args(write).arg(path).arg(text).status().unwrap().success());
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
        }

        /// An installed old version, its rollback copy (as `launch` makes
        /// it), and an installer that puts `new_game` in place and exits
        /// with `installer_exit`.
        fn setup(name: &str, new_game: &str, installer_exit: i32) -> Setup {
            let dir = std::env::temp_dir().join(format!("voxelcraft-win-watch-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let (app, updates) = (dir.join("app"), dir.join("updates"));
            std::fs::create_dir_all(&app).unwrap();
            std::fs::create_dir_all(&updates).unwrap();
            let version = Version(1, 0, 1);
            script(&app.join(WINDOWS_GAME), &format!("echo \"$@\" > '{}'", dir.join("old-ran").display()));
            std::fs::write(app.join("INSTALL.txt"), "old").unwrap();
            copy_files(&app, &rollback_dir(&updates, version)).unwrap();
            let new = dir.join("new-game");
            script(&new, new_game);
            let installer = dir.join("setup");
            script(
                &installer,
                &format!(
                    "echo \"$@\" > '{log}'\ncp '{new}' '{game}'\necho new > '{readme}'\nexit {installer_exit}",
                    log = dir.join("installer-args").display(),
                    new = new.display(),
                    game = app.join(WINDOWS_GAME).display(),
                    readme = app.join("INSTALL.txt").display(),
                ),
            );
            let job = WindowsFinish {
                pid: 4242,
                installer,
                app,
                updates,
                version,
                game_args: vec!["--data-dir".into(), "D:/data".into()],
            };
            Setup { dir, job }
        }

        /// The file's text once the stand-in has written a whole line (the
        /// shell creates the file before `echo` writes to it).
        fn wait_for(path: &Path) -> String {
            let until = Instant::now() + WAIT;
            loop {
                if let Ok(text) = std::fs::read_to_string(path)
                    && text.ends_with('\n')
                {
                    return text;
                }
                assert!(Instant::now() < until, "{} never appeared", path.display());
                std::thread::sleep(Duration::from_millis(50));
            }
        }

        /// Only how long a test hangs when something is broken.
        const WAIT: Duration = Duration::from_secs(60);

        #[test]
        fn a_new_version_that_starts_is_kept() {
            let s = setup("starts", "", 0);
            // The new version reports that it started, as `after_start` does.
            let marker = super::super::super::started_marker(&s.job.updates, s.job.version);
            script(&s.dir.join("new-game"), &format!("touch '{}'\nsleep 5", marker.display()));
            assert_eq!(s.job.run(WAIT, WAIT), 0);
            assert_eq!(std::fs::read_to_string(s.job.app.join("INSTALL.txt")).unwrap(), "new\n");
            assert!(!rollback_dir(&s.job.updates, s.job.version).exists(), "the old copy is removed");
            assert!(!s.dir.join("old-ran").exists());
            let args = std::fs::read_to_string(s.dir.join("installer-args")).unwrap();
            assert_eq!(args.trim(), "/SILENT /SUPPRESSMSGBOXES /NORESTART /UPDATE=1 /WATCHED=1 /WAITPID=4242");
            let log = std::fs::read_to_string(s.job.updates.join("update.log")).unwrap();
            assert!(log.contains("the new version started"), "{log}");
            let _ = std::fs::remove_dir_all(&s.dir);
        }

        #[test]
        fn a_new_version_that_doesnt_start_is_rolled_back() {
            // It exits at once without reporting that it started.
            let s = setup("crashes", "exit 3", 0);
            assert_eq!(s.job.run(WAIT, WAIT), 1);
            assert_eq!(std::fs::read_to_string(s.job.app.join("INSTALL.txt")).unwrap(), "old");
            // The old game is back in place and reopened with the game's options.
            assert_eq!(wait_for(&s.dir.join("old-ran")).trim(), "--data-dir D:/data");
            assert!(!rollback_dir(&s.job.updates, s.job.version).exists());
            let log = std::fs::read_to_string(s.job.updates.join("update.log")).unwrap();
            assert!(log.contains("restoring the previous version"), "{log}");
            // The reopened game isn't kept from the lock (it reports the failure).
            super::super::super::tests::lock_once_free(&s.job.updates.join("update.lock"));
            let _ = std::fs::remove_dir_all(&s.dir);
        }

        #[test]
        fn a_new_version_that_hangs_is_rolled_back_after_the_wait() {
            let s = setup("hangs", "sleep 30", 0);
            assert_eq!(s.job.run(WAIT, Duration::from_millis(500)), 1);
            assert_eq!(std::fs::read_to_string(s.job.app.join("INSTALL.txt")).unwrap(), "old");
            assert_eq!(wait_for(&s.dir.join("old-ran")).trim(), "--data-dir D:/data");
            let _ = std::fs::remove_dir_all(&s.dir);
        }

        #[test]
        fn a_failed_install_reopens_the_installed_version() {
            // Inno Setup rolls a failed install back itself; here the
            // stand-in leaves the old game in place.
            let s = setup("fails", "", 1);
            let old = s.dir.join("old-game");
            std::fs::copy(s.job.app.join(WINDOWS_GAME), &old).unwrap();
            script(
                &s.job.installer,
                &format!("cp '{}' '{}'\nexit 1", old.display(), s.job.app.join(WINDOWS_GAME).display()),
            );
            assert_eq!(s.job.run(WAIT, WAIT), 1);
            assert_eq!(wait_for(&s.dir.join("old-ran")).trim(), "--data-dir D:/data");
            let _ = std::fs::remove_dir_all(&s.dir);
        }

        #[test]
        fn waits_for_the_game_to_let_go_of_the_update() {
            let s = setup("locked", "", 0);
            let held = super::super::super::lock_file(&s.job.updates.join("update.lock")).unwrap();
            assert_eq!(s.job.run(Duration::from_millis(300), WAIT), 1);
            assert!(!s.dir.join("installer-args").exists(), "never installs under a running game");
            drop(held);
            let _ = std::fs::remove_dir_all(&s.dir);
        }

        #[test]
        fn parses_its_arguments() {
            let args: Vec<OsString> =
                ["12", "C:/u/1.0.1/setup.exe", "C:/app", "C:/u", "1.0.1", "--data-dir", "D:/"].map(Into::into).into();
            let job = WindowsFinish::parse(&args).unwrap();
            assert_eq!((job.pid, job.version), (12, Version(1, 0, 1)));
            assert_eq!(job.game_args, [OsString::from("--data-dir"), "D:/".into()]);
            assert!(WindowsFinish::parse(&args[..4]).is_none());
        }
    }

    #[test]
    fn test_builds_cannot_replace_themselves() {
        // The test binary lives in target/, not in an installer's folder or an app.
        assert!(detect().is_err());
    }

    #[test]
    fn mac_installs_lock_beside_the_app() {
        let mac = Install::Mac { bundle: "/Applications/VoxelCraft.app".into() };
        let updates = Path::new("/data/updates");
        assert_eq!(
            mac.lock_paths(updates),
            [updates.join("update.lock"), PathBuf::from("/Applications/.VoxelCraft-update.lock")]
        );
        assert_eq!(Install::Windows.lock_paths(updates), [updates.join("update.lock")]);
    }

    /// The handoff to the watcher: a lock inherited by a child process stays
    /// held after the game drops (or exits with) its own handle.
    #[cfg(target_os = "macos")]
    #[test]
    fn an_inherited_lock_outlives_the_game() {
        use std::os::fd::AsRawFd;
        let dir = std::env::temp_dir().join(format!("voxelcraft-handoff-{}", std::process::id()));
        let path = dir.join("update.lock");
        let lock = super::super::lock_file(&path).unwrap();
        let fd = lock.as_raw_fd();
        assert!(set_inherited(fd, true));
        let mut watcher = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        assert!(set_inherited(fd, false));
        drop(lock);
        assert!(super::super::lock_file(&path).is_err(), "the watcher still holds it");
        watcher.kill().unwrap();
        watcher.wait().unwrap();
        // Released when the watcher ends. Another test's child started while
        // the descriptor was inheritable holds it until that child exits.
        super::super::tests::lock_once_free(&path);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn swaps_folders_atomically() {
        let dir = std::env::temp_dir().join(format!("voxelcraft-swap-{}", std::process::id()));
        let (a, b) = (dir.join("a.app"), dir.join("b.app"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("v"), "new").unwrap();
        std::fs::write(b.join("v"), "old").unwrap();
        swap(&a, &b).unwrap();
        assert_eq!(std::fs::read_to_string(b.join("v")).unwrap(), "new");
        assert_eq!(std::fs::read_to_string(a.join("v")).unwrap(), "old");
        assert!(swap(&dir.join("missing"), &b).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
