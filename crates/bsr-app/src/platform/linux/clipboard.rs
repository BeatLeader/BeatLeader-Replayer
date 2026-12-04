use std::cell::RefCell;

/// Under Wayland the window's own connection's data device: XWayland's CLIPBOARD (arboard's) follows the Wayland
/// selection only while an X11 window has the focus.
enum Clipboard {
    Wayland(smithay_clipboard::Clipboard),
    X11(arboard::Clipboard),
}

thread_local! {
    static CLIPBOARD: RefCell<Option<Clipboard>> = const { RefCell::new(None) };
}

pub(super) fn init_clipboard(window: &winit::window::Window) {
    use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
    let Ok(handle) = window.display_handle() else {
        return;
    };
    if let RawDisplayHandle::Wayland(wayland) = handle.as_raw() {
        // SAFETY: winit's wl_display, alive while the event loop lives; drop_clipboard ends the clipboard's worker
        // before main drops the event loop
        let clipboard = unsafe { smithay_clipboard::Clipboard::new(wayland.display.as_ptr()) };
        CLIPBOARD.with(|cell| *cell.borrow_mut() = Some(Clipboard::Wayland(clipboard)));
        println!(
            "{}",
            serde_json::json!({"event": "clipboard", "via": "wayland"})
        );
    } else {
        println!(
            "{}",
            serde_json::json!({"event": "clipboard", "via": "x11"})
        );
    }
}

pub(super) fn drop_clipboard() {
    let _ = CLIPBOARD.try_with(|cell| cell.borrow_mut().take());
}

fn with_clipboard<T>(f: impl FnOnce(&mut Clipboard) -> Option<T>) -> Option<T> {
    CLIPBOARD.with(|cell| {
        let mut clipboard = cell.borrow_mut();
        if clipboard.is_none() {
            match arboard::Clipboard::new() {
                Ok(x11) => *clipboard = Some(Clipboard::X11(x11)),
                Err(e) => {
                    eprintln!("clipboard: {e}");
                    return None;
                }
            }
        }
        clipboard.as_mut().and_then(f)
    })
}

pub(crate) fn clipboard_text() -> Option<String> {
    with_clipboard(|clipboard| match clipboard {
        Clipboard::Wayland(wayland) => wayland
            .load()
            .map_err(|e| eprintln!("clipboard (wayland): {e}"))
            .ok(),
        Clipboard::X11(x11) => x11.get_text().ok(),
    })
}

pub(crate) fn set_clipboard_text(text: &str) {
    let _ = with_clipboard(|clipboard| match clipboard {
        Clipboard::Wayland(wayland) => {
            wayland.store(text.to_owned());
            Some(())
        }
        Clipboard::X11(x11) => x11
            .set_text(text.to_owned())
            .map_err(|e| eprintln!("clipboard: {e}"))
            .ok(),
    });
}
