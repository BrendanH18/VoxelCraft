//! `--check-mod <folder or zip>...`, for the authors of mods: the report of
//! [`voxelcraft::mods::check`] on standard output, with what the mods log.

use std::ffi::OsString;
use std::io::{self, Write};

/// Runs the check when the program was started for one, and returns its exit
/// code: 0 without errors, 1 with some and 2 when no package was named.
pub fn run(mut arguments: impl Iterator<Item = OsString>) -> Option<i32> {
    if arguments.next()? != "--check-mod" {
        return None;
    }
    #[cfg(windows)]
    console();
    let paths: Vec<_> = arguments.map(Into::into).collect();
    if paths.is_empty() {
        eprintln!("--check-mod needs the folder or zip of a mod");
        return Some(2);
    }
    // The mods' own lines only: the report has the rest.
    env_logger::Builder::new()
        .filter(Some("voxelcraft::mods"), log::LevelFilter::Debug)
        .target(env_logger::Target::Stdout)
        .format(|out, r| {
            let line = r.args().to_string();
            if line.starts_with('[') {
                writeln!(out, "    log {}: {line}", r.level().as_str().to_lowercase())
            } else {
                Ok(())
            }
        })
        .init();
    match voxelcraft::mods::check::run(paths, &mut io::stdout()) {
        Ok(good) => Some(i32::from(!good)),
        // Whoever read the report has gone.
        Err(_) => Some(1),
    }
}

/// A released Windows game is no console program, so it has to ask for the
/// console it was started from. Output that is redirected stays so.
#[cfg(windows)]
fn console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
    }
    const PARENT: u32 = u32::MAX;
    // SAFETY: a plain kernel32 call, before any other thread runs. It fails
    // when there is a console already or none to attach to.
    unsafe { AttachConsole(PARENT) };
}
