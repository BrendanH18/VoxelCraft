//! A graphics failure may precede the first usable frame. Preserve a
//! diagnostic for the log, for command-line tools and for desktop players
//! who launched a GUI build without a console.
use std::path::Path;

pub fn exit(root: &Path, interactive: bool, reason: impl std::fmt::Display) -> ! {
    let log = root.join(crate::data::LOG_FILE);
    let message = format!("VoxelCraft could not continue rendering.\n\n{reason}\n\nLog file: {}", log.display());
    log::error!("{message}");
    eprintln!("{message}");
    if interactive {
        alert(&message);
    }
    std::process::exit(1);
}

#[cfg(windows)]
fn alert(message: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(window: *mut std::ffi::c_void, text: *const u16, caption: *const u16, flags: u32) -> i32;
    }
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let text = wide(message);
    let title = wide("VoxelCraft graphics error");
    const MB_ICONERROR: u32 = 0x10;
    // SAFETY: a parentless synchronous dialog. Both UTF-16 strings
    // are terminated and live until the dialog is dismissed.
    unsafe {
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_ICONERROR);
    }
}

#[cfg(target_os = "macos")]
fn alert(message: &str) {
    use objc2::{
        msg_send,
        rc::Retained,
        runtime::{AnyClass, AnyObject},
    };
    let Some(alert) = AnyClass::get(c"NSAlert") else { return };
    let Some(string) = AnyClass::get(c"NSString") else { return };
    let Ok(text) = std::ffi::CString::new(message) else { return };
    // SAFETY: runs on the main thread, after leaving winit. The strings
    // are valid UTF-8. NSAlert retains its message strings for runModal.
    unsafe {
        let dialog: Retained<AnyObject> = msg_send![alert, new];
        let title: Retained<AnyObject> = msg_send![string, stringWithUTF8String: c"VoxelCraft graphics error".as_ptr()];
        let detail: Retained<AnyObject> = msg_send![string, stringWithUTF8String: text.as_ptr()];
        let _: () = msg_send![&*dialog, setMessageText: &*title];
        let _: () = msg_send![&*dialog, setInformativeText: &*detail];
        let _: isize = msg_send![&*dialog, runModal];
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn alert(_message: &str) {}
