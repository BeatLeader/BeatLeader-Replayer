use windows::Win32::Foundation::{CloseHandle, LocalFree, FILETIME, HANDLE, HLOCAL};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetProcessTimes, GetThreadDescription, GetThreadTimes,
    OpenThread, THREAD_QUERY_LIMITED_INFORMATION,
};

use crate::platform::threads::{group_threads, ThreadGroup};

const TICKS_PER_SECOND: f64 = 1e7;
const TICKS_PER_MS: f64 = 1e4;

fn ticks(time: &FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

pub(crate) fn process_cpu_seconds() -> Option<f64> {
    let [mut creation, mut exit, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: the current process' pseudo handle and four out structs
    unsafe {
        GetProcessTimes(
            GetCurrentProcess(),
            &mut creation,
            &mut exit,
            &mut kernel,
            &mut user,
        )
    }
    .ok()?;
    Some((ticks(&kernel) + ticks(&user)) as f64 / TICKS_PER_SECOND)
}

pub(crate) fn thread_cpu() -> Vec<ThreadGroup> {
    let mut threads = Vec::new();
    // SAFETY: a thread snapshot walked with a sized entry; each opened handle closed, each description freed
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) else {
            return Vec::new();
        };
        let me = GetCurrentProcessId();
        let mut entry = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut more = Thread32First(snapshot, &mut entry).is_ok();
        while more {
            if entry.th32OwnerProcessID == me {
                if let Ok(thread) =
                    OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, entry.th32ThreadID)
                {
                    threads.push((thread_name(thread), thread_ms(thread)));
                    let _ = CloseHandle(thread);
                }
            }
            more = Thread32Next(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    group_threads(threads)
}

fn thread_ms(thread: HANDLE) -> f64 {
    let [mut creation, mut exit, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: four out structs; a bad handle only fails the call
    match unsafe { GetThreadTimes(thread, &mut creation, &mut exit, &mut kernel, &mut user) } {
        Ok(()) => (ticks(&kernel) + ticks(&user)) as f64 / TICKS_PER_MS,
        Err(_) => 0.0,
    }
}

fn thread_name(thread: HANDLE) -> String {
    // SAFETY: the description is read up to its NUL, then freed
    unsafe {
        match GetThreadDescription(thread) {
            Ok(description) if !description.is_null() => {
                let name = String::from_utf16_lossy(description.as_wide());
                LocalFree(Some(HLOCAL(description.0.cast())));
                name
            }
            _ => String::new(),
        }
    }
}
