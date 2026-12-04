use windows::core::w;
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Console::{
    AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE, STD_HANDLE,
    STD_OUTPUT_HANDLE,
};

/// A GUI-subsystem release build has no stdout / stderr of its own: the parent's console (if any) takes the missing
/// ones, redirected handles stay.
pub(crate) fn attach_parent_console() {
    // SAFETY: the standard handles are read and set by value
    let missing = |which: STD_HANDLE| unsafe { GetStdHandle(which) }.is_err();
    if !missing(STD_OUTPUT_HANDLE) && !missing(STD_ERROR_HANDLE) {
        return;
    }
    // SAFETY: no arguments but the parent's pseudo id
    if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_err() {
        return;
    }
    for which in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        if !missing(which) {
            continue;
        }
        // SAFETY: a static wide string; the handle becomes the process' standard handle
        unsafe {
            if let Ok(console) = CreateFileW(
                w!("CONOUT$"),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            ) {
                let _ = SetStdHandle(which, console);
            }
        }
    }
}
