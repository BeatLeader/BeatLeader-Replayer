use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

/// ShellExecute's own rule: a result above 32 is success.
fn shell_open(target: &str) -> bool {
    // SAFETY: the strings live through the call
    let instance = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(target),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    instance.0 as isize > 32
}

pub(crate) fn open_url(url: &str) {
    if url.starts_with("https://") {
        shell_open(url);
    }
}

pub(super) fn open_settings(uri: &str) -> bool {
    uri.starts_with("ms-settings:") && shell_open(uri)
}
