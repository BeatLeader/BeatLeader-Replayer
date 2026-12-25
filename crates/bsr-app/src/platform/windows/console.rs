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
/// ones, redirected handles stay (attaching may point them at the console, so they are set again).
pub(crate) fn attach_parent_console() {
    // SAFETY: the standard handles are read and set by value
    let handle = |which: STD_HANDLE| unsafe { GetStdHandle(which) }.ok();
    let given = [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE].map(|which| (which, handle(which)));
    if given.iter().all(|(_, handle)| handle.is_some()) {
        return;
    }
    // SAFETY: no arguments but the parent's pseudo id
    if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_err() {
        return;
    }
    for (which, redirected) in given {
        if let Some(redirected) = redirected {
            // SAFETY: the process' own handle, still open
            let _ = unsafe { SetStdHandle(which, redirected) };
            continue;
        }
        if handle(which).is_some() {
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
