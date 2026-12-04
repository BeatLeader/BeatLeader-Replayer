use objc2::MainThreadMarker;
use objc2_foundation::{NSDictionary, NSString, NSURL};
use objc2_ui_kit::{UIApplication, UIPasteboard};

/// iOS may ask the user once per app before a paste from another app.
pub(crate) fn clipboard_text() -> Option<String> {
    let board = UIPasteboard::generalPasteboard();
    // SAFETY: a property read on the shared pasteboard
    unsafe { board.string() }.map(|s| s.to_string())
}

pub(crate) fn set_clipboard_text(text: &str) {
    let board = UIPasteboard::generalPasteboard();
    // SAFETY: a property write on the shared pasteboard
    unsafe { board.setString(Some(&NSString::from_str(text))) };
}

pub(crate) fn open_url(url: &str) {
    if url.starts_with("https://") {
        open_with_application(url);
    }
}

/// The app's own link comes back through the scene's openURLContexts (simctl openurl makes iPadOS 26 ask for a
/// confirmation first).
pub(crate) fn open_own_link(url: &str) {
    if url.starts_with("beatleader-replays://") {
        open_with_application(url);
    }
}

fn open_with_application(url: &str) {
    let Some(main_thread) = MainThreadMarker::new() else {
        return;
    };
    let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) else {
        return;
    };
    let application = UIApplication::sharedApplication(main_thread);
    let options = NSDictionary::new();
    // SAFETY: an empty options dictionary, no completion handler
    unsafe { application.openURL_options_completionHandler(&url, &options, None) };
}
