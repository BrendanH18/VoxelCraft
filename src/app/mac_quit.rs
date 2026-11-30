//! v1.0 R17b: macOS Command-Q as a close request (UX-05a).
//!
//! winit 0.30's default app menu sends `terminate:` for Quit (Command-Q),
//! and its application delegate has no `applicationShouldTerminate:`, so
//! AppKit ends the app at once: winit sees only `applicationWillTerminate:`
//! and the game only `LoopExiting`, too late to ask about an unwritable
//! `options.txt`. Java's client runs on GLFW, whose delegate answers
//! `applicationShouldTerminate:` with Cancel and sends each window a close
//! request instead. [`install`] gives winit's delegate the same answer: it
//! cancels the termination and records a request, which the event loop
//! ([`take`], from `App::about_to_wait`) handles as the window's close
//! request: options saved, or "Couldn't save options" with Quit Anyway or
//! Cancel. The Dock's Quit and logging out arrive the same way.

use std::sync::atomic::{AtomicBool, Ordering};

/// A Quit that AppKit asked about and the game hasn't handled yet.
static REQUESTED: AtomicBool = AtomicBool::new(false);

/// Whether Quit was chosen since the last call.
pub(super) fn take() -> bool {
    REQUESTED.swap(false, Ordering::AcqRel)
}

/// `applicationShouldTerminate:`: records the request and answers
/// `NSTerminateCancel` (0).
#[cfg(target_os = "macos")]
extern "C-unwind" fn should_terminate(
    _delegate: *mut objc2::runtime::AnyObject,
    _cmd: objc2::runtime::Sel,
    _sender: *mut objc2::runtime::AnyObject,
) -> usize {
    REQUESTED.store(true, Ordering::Release);
    0
}

/// Adds `applicationShouldTerminate:` to winit's application delegate.
/// Call it after the event loop is made (which sets the delegate).
#[cfg(target_os = "macos")]
pub(crate) fn install() {
    use objc2::runtime::{AnyClass, AnyObject, Imp};
    use objc2::{msg_send, sel};
    let Some(class) = AnyClass::get(c"WinitApplicationDelegate") else {
        log::warn!("no winit application delegate; Command-Q quits without asking");
        return;
    };
    type ShouldTerminate = extern "C-unwind" fn(*mut AnyObject, objc2::runtime::Sel, *mut AnyObject) -> usize;
    // SAFETY: the method takes the receiver, the selector and one object
    // and returns an `NSUInteger`, as its type encoding "Q@:@" says; the
    // runtime calls it through that signature.
    let added = unsafe {
        let imp: Imp = std::mem::transmute::<ShouldTerminate, Imp>(should_terminate);
        objc2::ffi::class_addMethod(
            std::ptr::from_ref(class).cast_mut(),
            sel!(applicationShouldTerminate:),
            imp,
            c"Q@:@".as_ptr(),
        )
    };
    if !added.as_bool() {
        log::warn!("winit's delegate already answers applicationShouldTerminate:; Command-Q is left to it");
        return;
    }
    // AppKit notes what its delegate answers when the delegate is set, so
    // it is set again to be asked.
    let Some(app_class) = AnyClass::get(c"NSApplication") else { return };
    // SAFETY: `sharedApplication`, `delegate` and `setDelegate:` are
    // NSApplication's own, called on the main thread before the loop runs;
    // winit's event loop keeps the delegate alive.
    unsafe {
        let app: *mut AnyObject = msg_send![app_class, sharedApplication];
        let delegate: *mut AnyObject = msg_send![app, delegate];
        if delegate.is_null() {
            return;
        }
        let _: () = msg_send![app, setDelegate: std::ptr::null_mut::<AnyObject>()];
        let _: () = msg_send![app, setDelegate: delegate];
    }
    log::info!("Command-Q asks the game to close");
}

/// Elsewhere Quit arrives as the window's own close request.
#[cfg(not(target_os = "macos"))]
pub(crate) fn install() {}

#[cfg(test)]
mod tests {
    #[test]
    fn a_request_is_taken_once() {
        assert!(!super::take());
        super::REQUESTED.store(true, std::sync::atomic::Ordering::Release);
        assert!(super::take());
        assert!(!super::take());
    }
}
