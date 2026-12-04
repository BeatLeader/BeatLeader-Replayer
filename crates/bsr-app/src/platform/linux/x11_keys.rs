use winit::raw_window_handle::{
    HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
};
use x11_dl::xlib;

/// "focus" (winit delivers keys only to its focused window), or a key such as "ctrl+v" or "Return" (X keysym names
/// after the modifiers) pressed and released through XSendEvent, which winit reads like a real key.
pub(super) fn send_x11_input(window: &winit::window::Window, spec: &str) -> Result<(), String> {
    let RawDisplayHandle::Xlib(display_handle) =
        window.display_handle().map_err(|e| e.to_string())?.as_raw()
    else {
        return Err("not an X11 window".into());
    };
    let RawWindowHandle::Xlib(window_handle) =
        window.window_handle().map_err(|e| e.to_string())?.as_raw()
    else {
        return Err("not an X11 window".into());
    };
    let display = display_handle
        .display
        .ok_or("no Xlib display")?
        .as_ptr()
        .cast::<xlib::Display>();
    let target = window_handle.window;
    let x = xlib::Xlib::open().map_err(|e| e.to_string())?;
    // SAFETY: winit's own Xlib display and window, used on the event loop's thread as winit itself does
    unsafe {
        if spec == "focus" {
            (x.XSetInputFocus)(display, target, xlib::RevertToParent, xlib::CurrentTime);
            (x.XFlush)(display);
            return Ok(());
        }
        let mut modifiers = 0;
        let mut key_name = spec;
        while let Some((modifier, rest)) = key_name.split_once('+') {
            modifiers |= match modifier {
                "ctrl" => xlib::ControlMask,
                "shift" => xlib::ShiftMask,
                "alt" => xlib::Mod1Mask,
                _ => return Err(format!("modifier {modifier}?")),
            };
            key_name = rest;
        }
        let keysym_name = std::ffi::CString::new(key_name).map_err(|e| e.to_string())?;
        let keysym = (x.XStringToKeysym)(keysym_name.as_ptr());
        let keycode = (x.XKeysymToKeycode)(display, keysym);
        if keycode == 0 {
            return Err(format!("no keycode for {key_name}"));
        }
        let root = (x.XDefaultRootWindow)(display);
        for event_type in [xlib::KeyPress, xlib::KeyRelease] {
            let key = xlib::XKeyEvent {
                type_: event_type,
                serial: 0,
                send_event: xlib::True,
                display,
                window: target,
                root,
                subwindow: 0,
                time: xlib::CurrentTime,
                x: 10,
                y: 10,
                x_root: 10,
                y_root: 10,
                state: modifiers,
                keycode: u32::from(keycode),
                same_screen: xlib::True,
            };
            let mut event = xlib::XEvent { key };
            // event mask 0: the event goes to the window's creator, this app
            (x.XSendEvent)(display, target, xlib::False, 0, &mut event);
        }
        (x.XFlush)(display);
    }
    Ok(())
}
