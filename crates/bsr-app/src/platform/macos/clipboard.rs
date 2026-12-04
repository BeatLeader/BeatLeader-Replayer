use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::NSString;

pub(crate) fn clipboard_text() -> Option<String> {
    let board = NSPasteboard::generalPasteboard();
    // SAFETY: AppKit's constant type string
    board
        .stringForType(unsafe { NSPasteboardTypeString })
        .map(|s| s.to_string())
}

pub(crate) fn set_clipboard_text(text: &str) {
    let board = NSPasteboard::generalPasteboard();
    board.clearContents();
    // SAFETY: as above
    board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString });
}
