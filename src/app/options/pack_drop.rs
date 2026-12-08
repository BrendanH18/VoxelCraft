//! v1.7 Track 4 (DEF-05): Java 26.3's file drop on the pack screens
//! (`PackSelectionScreen.onFilesDrop`), shared by Resource Packs and
//! Select Data Packs: the question (`pack.dropConfirm` with the files'
//! names), then the copy ([`voxelcraft::resource_pack::drop`]) and what
//! Java shows after it: the symbolic link warning, the copy failure toast
//! (`pack.copyFailure` with the folder) and the non-pack entries
//! (`pack.dropRejected.*`).

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use voxelcraft::resource_pack::{drop, strings};

use crate::app::gui::{Confirm, Host, Notice, Step};

/// The files the player agreed to add, for the screen's next tick.
pub(in crate::app) type Pending = Rc<RefCell<Option<Vec<PathBuf>>>>;

/// Java's text with the game's name.
fn text(key: &str) -> String {
    strings::get(key).replace("Minecraft", "VoxelCraft")
}

/// The question: Yes leaves the files in `pending`.
pub(in crate::app) fn confirm<H: Host + 'static>(files: Vec<PathBuf>, pending: &Pending) -> Step<H> {
    let names = drop::names(&files);
    let cell = Rc::clone(pending);
    Step::push(
        Confirm::new(text("pack.dropConfirm"), vec![names], strings::get("gui.yes"), move |_: &mut H| {
            *cell.borrow_mut() = Some(files);
            Step::Stay
        })
        .no(strings::get("gui.no")),
    )
}

/// The confirmed drop into `dir`: whether any pack was copied (the lists
/// are read again), and the screen Java shows next. `toast` gets the copy
/// failure's title and folder.
pub(in crate::app) fn finish<H: Host + 'static>(
    files: &[PathBuf],
    dir: &Path,
    toast: impl FnOnce(String, String),
) -> (bool, Step<H>) {
    let out = drop::add_packs(files, dir);
    if out.symlinks {
        // `NoticeWithLinkScreen.createPackSymlinkWarningScreen` (its link
        // to Mojang's help page is left out).
        let message = text("symlink_warning.message.pack");
        let message = message.split(" Please visit").next().unwrap_or(&message).to_string();
        return (false, Step::push(Notice::new(text("symlink_warning.title.pack"), vec![message])));
    }
    if out.failed {
        toast(strings::get("pack.copyFailure"), dir.display().to_string());
    }
    if out.rejected.is_empty() {
        return (out.copied > 0, Step::Stay);
    }
    let message = strings::get("pack.dropRejected.message").replace("%s", &drop::names(&out.rejected));
    let lines = message.split('\n').map(str::to_string).collect();
    (out.copied > 0, Step::push(Notice::new(strings::get("pack.dropRejected.title"), lines)))
}
