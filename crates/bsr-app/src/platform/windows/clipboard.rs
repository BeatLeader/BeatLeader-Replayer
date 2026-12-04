use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

/// CF_UNICODETEXT (the windows crate has it only in the large System_Ole module)
const UNICODE_TEXT: u32 = 13;

pub(crate) fn clipboard_text() -> Option<String> {
    // SAFETY: the clipboard opened and closed here; its memory read only while locked, up to its NUL
    unsafe {
        OpenClipboard(None).ok()?;
        let mut text = None;
        if let Ok(data) = GetClipboardData(UNICODE_TEXT) {
            let memory = HGLOBAL(data.0);
            let chars = GlobalLock(memory).cast::<u16>();
            if !chars.is_null() {
                let len = (0..).take_while(|&i| *chars.add(i) != 0).count();
                text = Some(String::from_utf16_lossy(std::slice::from_raw_parts(
                    chars, len,
                )));
                let _ = GlobalUnlock(memory);
            }
        }
        let _ = CloseClipboard();
        text
    }
}

pub(crate) fn set_clipboard_text(text: &str) {
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // SAFETY: a moveable block of the text's size, filled while locked; the clipboard owns it once set
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        if let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2) {
            let chars = GlobalLock(memory).cast::<u16>();
            if chars.is_null() {
                let _ = GlobalFree(Some(memory));
            } else {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), chars, wide.len());
                let _ = GlobalUnlock(memory);
                if SetClipboardData(UNICODE_TEXT, Some(HANDLE(memory.0))).is_err() {
                    let _ = GlobalFree(Some(memory));
                }
            }
        }
        let _ = CloseClipboard();
    }
}
