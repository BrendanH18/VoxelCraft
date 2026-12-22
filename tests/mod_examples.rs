//! v1.13 Track 12: the example mods of `sdk/examples`, compiled by
//! `scripts/build-mods.sh`, and the real program. Without the script's
//! folder this is skipped. How the ones with code play is tested in
//! `src/app/mods/tests/examples.rs`.
#![cfg(feature = "client")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The folder of built examples. None, with a message, where there is none.
fn built() -> Option<PathBuf> {
    if let Some(named) = std::env::var_os("VC_MOD_EXAMPLES") {
        // CI names the folder, and then has to have it.
        let named = PathBuf::from(named);
        assert!(named.is_dir(), "{} isn't there", named.display());
        return Some(named);
    }
    let default = Path::new(env!("CARGO_MANIFEST_DIR")).join("sdk/target/mods");
    if !default.is_dir() {
        eprintln!("skipped: {} isn't there; scripts/build-mods.sh builds it", default.display());
        return None;
    }
    Some(default)
}

fn check(packages: &[PathBuf]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_voxelcraft")).arg("--check-mod").args(packages).output().unwrap();
    let text = String::from_utf8(out.stdout).unwrap() + &String::from_utf8(out.stderr).unwrap();
    assert!(out.status.success(), "{text}");
    text
}

#[test]
fn the_examples_pass_the_check() {
    let Some(built) = built() else { return };
    let mut all: Vec<PathBuf> = fs::read_dir(&built).unwrap().map(|e| e.unwrap().path()).collect();
    all.sort();
    let names: Vec<_> = all.iter().map(|p| p.file_name().unwrap().to_str().unwrap()).collect();
    let sources = Path::new(env!("CARGO_MANIFEST_DIR")).join("sdk/examples");
    let mut wanted: Vec<_> = fs::read_dir(sources).unwrap().map(|e| e.unwrap().file_name()).collect();
    wanted.sort();
    assert_eq!(names, wanted, "scripts/build-mods.sh builds every example");
    for one in &all {
        let text = check(std::slice::from_ref(one));
        // An author who starts from one must not start with a warning.
        assert!(!text.contains("warning"), "{text}");
    }
    // And all of them play together.
    let text = check(&all);
    for line in ["block moonstone:moonstone_lamp \"Moonstone Lamp\"", "item moonstone:moonstone \"Moonstone\""] {
        assert!(text.contains(line), "{text}");
    }
}
