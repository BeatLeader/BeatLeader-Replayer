//! The platform's own calls, behind cfg: the per-user folders (never beside the program), the clipboard, the file and
//! folder dialogs, links, CPU time, the files and links the system opens with the app, mapped font files. Linux:
//! platform_linux.rs; iOS: platform_ios.rs.

use std::path::PathBuf;

#[cfg(target_os = "linux")]
#[path = "platform_linux.rs"]
pub mod linux;

#[cfg(target_os = "linux")]
pub use linux::file_uri;

// iOS: the scene delegate (winit has no scenes), the container's folders, UIKit's services
#[cfg(target_os = "ios")]
#[path = "platform_ios.rs"]
pub mod ios;

/// The macOS bundle's identifier (Info.plist CFBundleIdentifier) and the per-user folders' name there.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const BUNDLE_ID: &str = "com.beatleader.replay";

/// The per-user folders: settings.json + state.json, the disk cache, bsr-app.log + crash.log.
pub struct UserDirs {
    pub config: Option<PathBuf>,
    pub cache: Option<PathBuf>,
    pub logs: Option<PathBuf>,
}

/// %APPDATA%\BeatLeader\Replays (roaming: the settings), %LOCALAPPDATA%\BeatLeader\Replays for the logs and its cache.
#[cfg(windows)]
pub fn user_dirs() -> UserDirs {
    let under = |var: &str| {
        std::env::var_os(var).map(|a| PathBuf::from(a).join("BeatLeader").join("Replays"))
    };
    let local = under("LOCALAPPDATA");
    UserDirs {
        config: under("APPDATA"),
        cache: local.as_ref().map(|l| l.join("cache")),
        logs: local,
    }
}

/// ~/Library/{Application Support, Caches, Logs}/<bundle id>.
#[cfg(target_os = "macos")]
pub fn user_dirs() -> UserDirs {
    let library = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library"));
    let under = |d: &str| library.as_ref().map(|l| l.join(d).join(BUNDLE_ID));
    UserDirs {
        config: under("Application Support"),
        cache: under("Caches"),
        logs: under("Logs"),
    }
}

/// The app's container.
#[cfg(target_os = "ios")]
pub fn user_dirs() -> UserDirs {
    ios::user_dirs()
}

/// The XDG config, cache and state directories, each under "beatleader-replays" (a plain lower-case name, as Linux
/// programs name their folders; the reverse-DNS id names the .desktop file, the icon, the MIME package).
#[cfg(not(any(windows, target_os = "macos", target_os = "ios")))]
pub fn user_dirs() -> UserDirs {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let xdg = |var: &str, dflt: &str| {
        std::env::var_os(var)
            .map(PathBuf::from)
            .or_else(|| home.as_ref().map(|h| h.join(dflt)))
            .map(|d| d.join("beatleader-replays"))
    };
    let state = xdg("XDG_STATE_HOME", ".local/state");
    UserDirs {
        config: xdg("XDG_CONFIG_HOME", ".config"),
        cache: xdg("XDG_CACHE_HOME", ".cache"),
        logs: state,
    }
}

/// The release build is a GUI-subsystem program: without inherited stdout / stderr it attaches to the parent's console
/// (if any) so the switches' output shows there; redirected handles are kept.
#[cfg(windows)]
pub fn attach_parent_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetStdHandle(which: u32) -> isize;
        fn SetStdHandle(which: u32, handle: isize) -> i32;
        fn AttachConsole(pid: u32) -> i32;
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            security: *const std::ffi::c_void,
            disposition: u32,
            flags: u32,
            template: isize,
        ) -> isize;
    }
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    const STD_ERROR_HANDLE: u32 = -12i32 as u32;
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    const GENERIC_READ_WRITE: u32 = 0x8000_0000 | 0x4000_0000;
    const FILE_SHARE_READ_WRITE: u32 = 1 | 2;
    const OPEN_EXISTING: u32 = 3;
    // SAFETY: the standard handles are read and set by value; CONOUT$ is a NUL-terminated wide string
    unsafe {
        let missing = |which: u32| {
            let h = GetStdHandle(which);
            h == 0 || h == -1
        };
        if !missing(STD_OUTPUT_HANDLE) && !missing(STD_ERROR_HANDLE) {
            return;
        }
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            return;
        }
        let conout = wide("CONOUT$");
        for which in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            if missing(which) {
                let h = CreateFileW(
                    conout.as_ptr(),
                    GENERIC_READ_WRITE,
                    FILE_SHARE_READ_WRITE,
                    std::ptr::null(),
                    OPEN_EXISTING,
                    0,
                    0,
                );
                if h != -1 {
                    SetStdHandle(which, h);
                }
            }
        }
    }
}

#[cfg(not(windows))]
pub fn attach_parent_console() {}

#[cfg(windows)]
#[repr(C)]
#[derive(Default)]
struct FileTime {
    low: u32,
    high: u32,
}

/// The process's CPU time so far (user + kernel, s).
#[cfg(windows)]
pub fn process_cpu_seconds() -> Option<f64> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> isize;
        fn GetProcessTimes(
            process: isize,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
    }
    let (mut c, mut e, mut k, mut u) = (
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
        FileTime::default(),
    );
    // SAFETY: the pseudo handle of the current process and four valid out pointers
    let ok = unsafe { GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u) };
    if ok == 0 {
        return None;
    }
    let t = |f: &FileTime| (((f.high as u64) << 32) | f.low as u64) as f64 / 1e7;
    Some(t(&k) + t(&u))
}

#[cfg(target_vendor = "apple")]
pub fn process_cpu_seconds() -> Option<f64> {
    // SAFETY: an out struct for the call
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: as above
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) } != 0 {
        return None;
    }
    let t = |v: libc::timeval| v.tv_sec as f64 + f64::from(v.tv_usec) / 1e6;
    Some(t(u.ru_utime) + t(u.ru_stime))
}

#[cfg(target_os = "linux")]
pub fn process_cpu_seconds() -> Option<f64> {
    linux::process_cpu_seconds()
}

#[cfg(not(any(windows, target_vendor = "apple", target_os = "linux")))]
pub fn process_cpu_seconds() -> Option<f64> {
    None
}

/// The threads' (name, ms) summed by name, each name's count, the costliest first (the net pool's workers as one).
#[cfg(any(windows, target_vendor = "apple", target_os = "linux"))]
fn group_threads(threads: Vec<(String, f64)>) -> Vec<(String, u32, f64)> {
    let mut out: Vec<(String, u32, f64)> = Vec::new();
    for (name, ms) in threads {
        let name = if name.is_empty() {
            "(none)".to_owned()
        } else if name.starts_with("net ") && name[4..].chars().all(|c| c.is_ascii_digit()) {
            "net pool".to_owned()
        } else {
            name
        };
        match out.iter_mut().find(|o| o.0 == name) {
            Some(o) => {
                o.1 += 1;
                o.2 += ms;
            }
            None => out.push((name, 1, ms)),
        }
    }
    out.sort_by(|a, b| b.2.total_cmp(&a.2));
    out
}

/// task_threads with THREAD_EXTENDED_INFO (the pthread name, user + system time).
#[cfg(target_vendor = "apple")]
pub fn thread_cpu() -> Vec<(String, u32, f64)> {
    extern "C" {
        fn mach_port_deallocate(
            task: libc::mach_port_t,
            name: libc::mach_port_t,
        ) -> libc::kern_return_t;
        // libc's task-port declarations are deprecated (for mach2): the C global the mach_task_self() macro reads
        static mach_task_self_: libc::mach_port_t;
    }
    let mut threads = Vec::new();
    // SAFETY: the task's thread list (a vm allocation of `n` ports, freed below with each port right), each thread's
    // extended info into a zeroed struct of the count's size
    unsafe {
        let task = mach_task_self_;
        let mut list: libc::thread_act_array_t = std::ptr::null_mut();
        let mut n: libc::mach_msg_type_number_t = 0;
        if libc::task_threads(task, &mut list, &mut n) != 0 || list.is_null() {
            return Vec::new();
        }
        for i in 0..n as usize {
            let th = *list.add(i);
            let mut info: libc::thread_extended_info = std::mem::zeroed();
            let mut count = libc::THREAD_EXTENDED_INFO_COUNT;
            if libc::thread_info(
                th,
                libc::THREAD_EXTENDED_INFO as libc::thread_flavor_t,
                (&mut info as *mut libc::thread_extended_info).cast(),
                &mut count,
            ) == 0
            {
                let ms = (info.pth_user_time + info.pth_system_time) as f64 / 1e6;
                let name = std::ffi::CStr::from_ptr(info.pth_name.as_ptr())
                    .to_string_lossy()
                    .into_owned();
                threads.push((name, ms));
            }
            mach_port_deallocate(task, th);
        }
        libc::vm_deallocate(
            task,
            list as libc::vm_address_t,
            n as usize * std::mem::size_of::<libc::thread_act_t>(),
        );
    }
    group_threads(threads)
}

/// This process's threads' CPU time (user + kernel, ms) by name, with each name's thread count; unnamed threads
/// (Media Foundation's, the driver's) are "(none)".
#[cfg(windows)]
pub fn thread_cpu() -> Vec<(String, u32, f64)> {
    #[repr(C)]
    struct ThreadEntry {
        size: u32,
        usage: u32,
        thread: u32,
        owner: u32,
        base_pri: i32,
        delta_pri: i32,
        flags: u32,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> isize;
        fn Thread32First(snap: isize, entry: *mut ThreadEntry) -> i32;
        fn Thread32Next(snap: isize, entry: *mut ThreadEntry) -> i32;
        fn OpenThread(access: u32, inherit: i32, id: u32) -> isize;
        fn GetThreadTimes(
            thread: isize,
            creation: *mut FileTime,
            exit: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn GetThreadDescription(thread: isize, description: *mut *mut u16) -> i32;
        fn LocalFree(mem: *mut u16) -> *mut u16;
        fn CloseHandle(h: isize) -> i32;
        fn GetCurrentProcessId() -> u32;
    }
    let mut threads: Vec<(String, f64)> = Vec::new();
    // SAFETY: a thread snapshot walked with a correctly sized entry; each opened handle closed, each description freed
    unsafe {
        let snap = CreateToolhelp32Snapshot(0x4, 0);
        if snap == -1 {
            return Vec::new();
        }
        let me = GetCurrentProcessId();
        let mut e = ThreadEntry {
            size: std::mem::size_of::<ThreadEntry>() as u32,
            usage: 0,
            thread: 0,
            owner: 0,
            base_pri: 0,
            delta_pri: 0,
            flags: 0,
        };
        let mut ok = Thread32First(snap, &mut e);
        while ok != 0 {
            if e.owner == me {
                let h = OpenThread(0x0800, 0, e.thread);
                if h != 0 {
                    let (mut c, mut x, mut k, mut u) = (
                        FileTime::default(),
                        FileTime::default(),
                        FileTime::default(),
                        FileTime::default(),
                    );
                    let ms = if GetThreadTimes(h, &mut c, &mut x, &mut k, &mut u) != 0 {
                        let t =
                            |f: &FileTime| (((f.high as u64) << 32) | f.low as u64) as f64 / 1e4;
                        t(&k) + t(&u)
                    } else {
                        0.0
                    };
                    let mut p: *mut u16 = std::ptr::null_mut();
                    let mut name = String::new();
                    if GetThreadDescription(h, &mut p) >= 0 && !p.is_null() {
                        let mut n = 0;
                        while *p.add(n) != 0 {
                            n += 1;
                        }
                        name = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
                        LocalFree(p);
                    }
                    CloseHandle(h);
                    threads.push((name, ms));
                }
            }
            ok = Thread32Next(snap, &mut e);
        }
        CloseHandle(snap);
    }
    group_threads(threads)
}

/// /proc/self/task's threads (comm: 15 characters; the main thread has the program's name).
#[cfg(target_os = "linux")]
pub fn thread_cpu() -> Vec<(String, u32, f64)> {
    group_threads(linux::threads())
}

#[cfg(not(any(windows, target_vendor = "apple", target_os = "linux")))]
pub fn thread_cpu() -> Vec<(String, u32, f64)> {
    Vec::new()
}

// The clipboard: egui-winit's own stays in-process without arboard.

#[cfg(windows)]
mod clip {
    #[link(name = "user32")]
    extern "system" {
        pub fn OpenClipboard(hwnd: isize) -> i32;
        pub fn CloseClipboard() -> i32;
        pub fn GetClipboardData(format: u32) -> isize;
        pub fn EmptyClipboard() -> i32;
        pub fn SetClipboardData(format: u32, mem: isize) -> isize;
    }
    #[link(name = "kernel32")]
    extern "system" {
        pub fn GlobalLock(mem: isize) -> *mut u16;
        pub fn GlobalUnlock(mem: isize) -> i32;
        pub fn GlobalAlloc(flags: u32, bytes: usize) -> isize;
        pub fn GlobalFree(mem: isize) -> isize;
    }
    pub const CF_UNICODETEXT: u32 = 13;
    pub const GMEM_MOVEABLE: u32 = 2;
}

/// The system clipboard's text (None: no text or no access).
#[cfg(windows)]
pub fn clipboard_text() -> Option<String> {
    use clip::*;
    // SAFETY: the clipboard is opened and closed here; the handle's memory is read only while locked, up to its NUL
    unsafe {
        if OpenClipboard(0) == 0 {
            return None;
        }
        let h = GetClipboardData(CF_UNICODETEXT);
        let mut out = None;
        if h != 0 {
            let p = GlobalLock(h);
            if !p.is_null() {
                let mut n = 0;
                while *p.add(n) != 0 {
                    n += 1;
                }
                out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
        out
    }
}

#[cfg(windows)]
pub fn set_clipboard_text(text: &str) {
    use clip::*;
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: a moveable global block of the text's size, filled while locked; the clipboard owns it once set
    unsafe {
        if OpenClipboard(0) == 0 {
            return;
        }
        EmptyClipboard();
        let h = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
        if h != 0 {
            let p = GlobalLock(h);
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
                GlobalUnlock(h);
                if SetClipboardData(CF_UNICODETEXT, h) == 0 {
                    GlobalFree(h);
                }
            } else {
                GlobalFree(h);
            }
        }
        CloseClipboard();
    }
}

#[cfg(target_os = "macos")]
pub fn clipboard_text() -> Option<String> {
    let board = objc2_app_kit::NSPasteboard::generalPasteboard();
    // SAFETY: NSPasteboardTypeString is AppKit's constant string
    board
        .stringForType(unsafe { objc2_app_kit::NSPasteboardTypeString })
        .map(|s| s.to_string())
}

#[cfg(target_os = "macos")]
pub fn set_clipboard_text(text: &str) {
    let board = objc2_app_kit::NSPasteboard::generalPasteboard();
    board.clearContents();
    // SAFETY: as above
    board.setString_forType(&objc2_foundation::NSString::from_str(text), unsafe {
        objc2_app_kit::NSPasteboardTypeString
    });
}

/// arboard (X11); under Wayland the window's own connection's data device, since XWayland's CLIPBOARD is not the
/// Wayland one while a Wayland window has the focus.
#[cfg(target_os = "linux")]
pub fn clipboard_text() -> Option<String> {
    linux::clipboard_text()
}

#[cfg(target_os = "linux")]
pub fn set_clipboard_text(text: &str) {
    linux::set_clipboard_text(text);
}

/// UIPasteboard's general pasteboard.
#[cfg(target_os = "ios")]
pub fn clipboard_text() -> Option<String> {
    ios::clipboard_text()
}

#[cfg(target_os = "ios")]
pub fn set_clipboard_text(text: &str) {
    ios::set_clipboard_text(text);
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux", target_os = "ios")))]
pub fn clipboard_text() -> Option<String> {
    None
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux", target_os = "ios")))]
pub fn set_clipboard_text(_text: &str) {}

/// The system's folder dialog; the answer arrives on the receiver (None: cancelled). Windows runs it on its own thread
/// (it has its own message loop); Apple begins a modeless picker on the main thread (the caller's).
pub fn pick_folder() -> std::sync::mpsc::Receiver<Option<std::path::PathBuf>> {
    let (tx, rx) = std::sync::mpsc::channel();
    #[cfg(target_os = "macos")]
    folder_panel(tx);
    #[cfg(target_os = "ios")]
    ios::folder_picker(tx);
    #[cfg(not(target_vendor = "apple"))]
    {
        let _ = std::thread::Builder::new()
            .name("folder dialog".into())
            .spawn(move || {
                #[cfg(not(target_os = "linux"))]
                let r = folder_dialog();
                // Linux: the portal's folder chooser
                #[cfg(target_os = "linux")]
                let r = linux::portal_dialog(None, "", dialog_proof())
                    .into_iter()
                    .next();
                let _ = tx.send(r);
            });
    }
    rx
}

/// prefers-reduced-motion: Windows reports it when "Animation effects" is off (SPI_GETCLIENTAREAANIMATION).
#[cfg(windows)]
pub fn reduced_motion() -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn SystemParametersInfoW(
            action: u32,
            param: u32,
            value: *mut std::ffi::c_void,
            ini: u32,
        ) -> i32;
    }
    const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
    let mut on: i32 = 1;
    // SAFETY: the action writes one BOOL into `on`
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut on as *mut i32).cast(),
            0,
        )
    };
    ok != 0 && on == 0
}

#[cfg(not(windows))]
pub fn reduced_motion() -> bool {
    false
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileDialog {
    OpenReplays,
    ImportSettings,
    ExportSettings,
    ImportHsv,
    ExportHsv,
    OpenPlaylist,
    /// index.html #hitSoundPicker
    HitSound,
    /// The start page's file button (start.js ACCEPT); a map's folder by its Info.dat.
    StartReplays,
    StartMaps,
}

/// The system's file dialog; the chosen paths arrive on the receiver (none: cancelled). Windows runs it on its own
/// thread; Apple begins a modeless picker on the main thread (the caller's). `name`: a save dialog's file name (empty:
/// its default).
pub fn file_dialog(
    kind: FileDialog,
    name: String,
) -> std::sync::mpsc::Receiver<Vec<std::path::PathBuf>> {
    let (tx, rx) = std::sync::mpsc::channel();
    #[cfg(target_os = "macos")]
    file_panel(kind, &name, tx);
    // iOS: a save goes to the app's Documents
    #[cfg(target_os = "ios")]
    ios::document_picker(kind, &name, tx);
    #[cfg(not(target_vendor = "apple"))]
    {
        let _ = std::thread::Builder::new()
            .name("file dialog".into())
            .spawn(move || {
                #[cfg(windows)]
                let r = file_dialog_windows(kind, &name);
                // Linux: the XDG desktop portal's FileChooser
                #[cfg(target_os = "linux")]
                let r = linux::portal_dialog(Some(kind), &name, dialog_proof());
                #[cfg(not(any(windows, target_os = "linux")))]
                let r = {
                    let _ = (kind, name);
                    Vec::new()
                };
                let _ = tx.send(r);
            });
    }
    rx
}

/// What a dialog asks for, as macOS's panels take it (Windows' dialogs keep their own filter lists of the same types).
#[derive(Clone, Debug, PartialEq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub struct PanelSpec {
    pub save: bool,
    pub title: &'static str,
    pub message: &'static str,
    pub types: &'static [&'static str],
    pub dirs: bool,
    pub files: bool,
    pub multiple: bool,
    pub name: Option<String>,
}

/// The same titles and types as Windows' dialogs; a map's folder is picked as a folder (Windows picks its Info.dat: the
/// Mac's panels filter by type, not by name).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn panel_spec(kind: FileDialog, name: &str) -> PanelSpec {
    let open = |title: &'static str,
                message: &'static str,
                types: &'static [&'static str],
                dirs: bool,
                multiple: bool| PanelSpec {
        save: false,
        title,
        message,
        types,
        dirs,
        files: true,
        multiple,
        name: None,
    };
    match kind {
        FileDialog::ExportSettings => PanelSpec { save: true, title: "Export settings", message: "Settings (.json)", types: &["json"], dirs: false, files: true, multiple: false, name: Some("web-replays-settings.json".into()) },
        FileDialog::ExportHsv => PanelSpec { save: true, title: "Export the hit score config", message: "HitScoreVisualizer config (.json)", types: &["json"], dirs: false, files: true, multiple: false, name: Some(if name.is_empty() { "HitScoreVisualizerConfig.json".into() } else { name.to_owned() }) },
        FileDialog::ImportHsv => open("Import a hit score config", "HitScoreVisualizer configs (.json, .hsv, .hsvconfig)", &["json", "hsv", "hsvconfig"], false, false),
        FileDialog::OpenPlaylist => open("Open a playlist", "Playlists (.bplist, .bsorlist, .json)", &["bplist", "bsorlist", "json"], false, false),
        FileDialog::HitSound => open("Choose a hit sound", "Sounds (.mp3, .wav, .ogg)", &["mp3", "wav", "ogg"], false, false),
        FileDialog::StartReplays => open("Open a replay, a map or a playlist", "Replays, map zips, playlists (.bsor, .bsortemp, .zip, .bplist, .bsorlist), or a map's folder", &["bsor", "bsortemp", "zip", "bplist", "bsorlist", "dat"], true, true),
        FileDialog::StartMaps => open("Open a map", "Map zips (.zip), or a map's folder", &["zip", "dat"], true, true),
        FileDialog::OpenReplays => open("Open replay files (a .bsor and its map's .zip)", "Replays and maps (.bsor, .bsortemp, .zip)", &["bsor", "bsortemp", "zip"], false, true),
        FileDialog::ImportSettings => open("Import settings", "Settings (.json)", &["json"], false, false),
    }
}

/// --dialog-proof "<answer>|...": no panel is shown; each is configured as for real, logged as a "dialogProof" event and
/// answered with the next answer (paths separated by ';', or `cancel`); past the last one, a cancel.
pub static DIALOG_PROOF: std::sync::Mutex<
    Option<std::collections::VecDeque<Vec<std::path::PathBuf>>>,
> = std::sync::Mutex::new(None);

#[cfg(any(target_vendor = "apple", target_os = "linux"))]
fn dialog_proof() -> Option<Vec<std::path::PathBuf>> {
    DIALOG_PROOF
        .lock()
        .ok()
        .and_then(|mut p| p.as_mut().map(|q| q.pop_front().unwrap_or_default()))
}

#[cfg(target_os = "macos")]
fn url_paths(urls: &[objc2::rc::Retained<objc2_foundation::NSURL>]) -> Vec<std::path::PathBuf> {
    urls.iter()
        .filter_map(|u| u.path())
        .map(|p| std::path::PathBuf::from(p.to_string()))
        .collect()
}

/// A configured panel read back from the object itself, with the answer it is given.
#[cfg(target_os = "macos")]
fn log_panel(
    dialog: &str,
    kind: &str,
    panel: &objc2_app_kit::NSSavePanel,
    open: Option<&objc2_app_kit::NSOpenPanel>,
    answer: &[std::path::PathBuf],
) {
    let types: Vec<serde_json::Value> = panel
        .allowedContentTypes()
        .iter()
        .map(|t| {
            serde_json::json!([
                t.identifier().to_string(),
                t.preferredFilenameExtension().map(|e| e.to_string())
            ])
        })
        .collect();
    let mut v = serde_json::json!({"event": "dialogProof", "dialog": dialog, "kind": kind, "panel": if open.is_some() { "NSOpenPanel" } else { "NSSavePanel" }, "title": panel.title().to_string(), "message": panel.message().to_string(), "types": types, "shown": false, "answer": answer.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()});
    match open {
        Some(o) => {
            v["files"] = o.canChooseFiles().into();
            v["dirs"] = o.canChooseDirectories().into();
            v["multiple"] = o.allowsMultipleSelection().into();
        }
        None => v["name"] = panel.nameFieldStringValue().to_string().into(),
    }
    println!("{v}");
}

/// Modeless (beginWithCompletionHandler) on the main thread.
#[cfg(target_os = "macos")]
fn file_panel(kind: FileDialog, name: &str, tx: std::sync::mpsc::Sender<Vec<std::path::PathBuf>>) {
    use objc2::rc::Retained;
    use objc2_app_kit::{NSModalResponse, NSModalResponseOK, NSOpenPanel, NSSavePanel};
    use objc2_foundation::{NSArray, NSString, NSURL};
    use objc2_uniform_type_identifiers::UTType;
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        let _ = tx.send(Vec::new());
        return;
    };
    let spec = panel_spec(kind, name);
    let open = (!spec.save).then(|| NSOpenPanel::openPanel(mtm));
    let panel: Retained<NSSavePanel> = match &open {
        Some(o) => Retained::into_super(o.clone()),
        None => NSSavePanel::savePanel(mtm),
    };
    panel.setTitle(Some(&NSString::from_str(spec.title)));
    panel.setMessage(Some(&NSString::from_str(spec.message)));
    // the types first, with the folder type where folders are chosen (else canChooseDirectories reads back false),
    // then the open panel's choices
    let mut types: Vec<Retained<UTType>> = spec
        .types
        .iter()
        .filter_map(|e| UTType::typeWithFilenameExtension(&NSString::from_str(e)))
        .collect();
    if spec.dirs {
        types.extend(UTType::typeWithIdentifier(&NSString::from_str(
            "public.folder",
        )));
    }
    panel.setAllowedContentTypes(&NSArray::from_retained_slice(&types));
    if let Some(o) = &open {
        o.setCanChooseFiles(spec.files);
        o.setCanChooseDirectories(spec.dirs);
        o.setAllowsMultipleSelection(spec.multiple);
    }
    if let Some(n) = &spec.name {
        panel.setNameFieldStringValue(&NSString::from_str(n));
    }
    if let Some(answer) = dialog_proof() {
        log_panel(
            "file",
            &format!("{kind:?}"),
            &panel,
            open.as_deref(),
            &answer,
        );
        // the completion's own conversion, the given paths as the panel's URLs
        let urls: Vec<Retained<NSURL>> = answer
            .iter()
            .map(|p| NSURL::fileURLWithPath(&NSString::from_str(&p.to_string_lossy())))
            .collect();
        let _ = tx.send(url_paths(&urls));
        return;
    }
    let tx = std::sync::Mutex::new(Some(tx));
    let answered = panel.clone();
    let handler = block2::RcBlock::new(move |response: NSModalResponse| {
        let urls: Vec<Retained<NSURL>> = if response != NSModalResponseOK {
            Vec::new()
        } else if let Some(o) = &open {
            o.URLs().to_vec()
        } else {
            answered.URL().into_iter().collect()
        };
        if let Some(tx) = tx.lock().ok().and_then(|mut t| t.take()) {
            let _ = tx.send(url_paths(&urls));
        }
    });
    panel.beginWithCompletionHandler(&handler);
}

#[cfg(windows)]
fn file_dialog_windows(kind: FileDialog, name: &str) -> Vec<std::path::PathBuf> {
    use windows::core::{w, Interface, HSTRING, PCWSTR};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
    use windows::Win32::UI::Shell::{
        FileOpenDialog, FileSaveDialog, IFileDialog, IFileOpenDialog, IFileSaveDialog, IShellItem,
        FOS_ALLOWMULTISELECT, FOS_FORCEFILESYSTEM, SIGDN_FILESYSPATH,
    };
    type Paths = windows::core::Result<Vec<std::path::PathBuf>>;
    // SAFETY: COM on this thread (STA, as the dialogs want), released at the end; each path string freed after copying
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_err() {
            return Vec::new();
        }
        let path_of = |item: &IShellItem| -> Option<std::path::PathBuf> {
            let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let p = name.to_string().ok();
            CoTaskMemFree(Some(name.0 as *const _));
            p.map(std::path::PathBuf::from)
        };
        let save = |filter: PCWSTR, file: &str, title: PCWSTR| -> Paths {
            let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
            let fd: IFileDialog = d.cast()?;
            fd.SetFileTypes(&[COMDLG_FILTERSPEC {
                pszName: filter,
                pszSpec: w!("*.json"),
            }])?;
            fd.SetFileName(&HSTRING::from(file))?;
            fd.SetDefaultExtension(w!("json"))?;
            fd.SetTitle(title)?;
            fd.Show(None)?;
            Ok(path_of(&fd.GetResult()?).into_iter().collect())
        };
        let open = |multiple: bool, filters: &[COMDLG_FILTERSPEC], title: PCWSTR| -> Paths {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let options = d.GetOptions()? | FOS_FORCEFILESYSTEM;
            d.SetOptions(if multiple {
                options | FOS_ALLOWMULTISELECT
            } else {
                options
            })?;
            d.SetFileTypes(filters)?;
            d.SetTitle(title)?;
            d.Show(None)?;
            let items = d.GetResults()?;
            let mut out = Vec::new();
            for i in 0..items.GetCount()? {
                if let Some(p) = path_of(&items.GetItemAt(i)?) {
                    out.push(p);
                }
            }
            Ok(out)
        };
        let filter = |name: PCWSTR, spec: PCWSTR| COMDLG_FILTERSPEC {
            pszName: name,
            pszSpec: spec,
        };
        let map_folder = filter(w!("A map's folder (its Info.dat)"), w!("Info.dat"));
        let result = match kind {
            FileDialog::ExportSettings => save(w!("Settings (*.json)"), "web-replays-settings.json", w!("Export settings")),
            FileDialog::ExportHsv => save(w!("HitScoreVisualizer config (*.json)"), if name.is_empty() { "HitScoreVisualizerConfig.json" } else { name }, w!("Export the hit score config")),
            FileDialog::ImportHsv => open(false, &[filter(w!("HitScoreVisualizer configs (*.json, *.hsv, *.hsvconfig)"), w!("*.json;*.hsv;*.hsvconfig"))], w!("Import a hit score config")),
            FileDialog::OpenPlaylist => open(false, &[filter(w!("Playlists (*.bplist, *.bsorlist, *.json)"), w!("*.bplist;*.bsorlist;*.json"))], w!("Open a playlist")),
            FileDialog::HitSound => open(false, &[filter(w!("Sounds (*.mp3, *.wav, *.ogg)"), w!("*.mp3;*.wav;*.ogg"))], w!("Choose a hit sound")),
            FileDialog::ImportSettings => open(false, &[filter(w!("Settings (*.json)"), w!("*.json"))], w!("Import settings")),
            FileDialog::OpenReplays => open(true, &[filter(w!("Replays and maps (*.bsor, *.bsortemp, *.zip)"), w!("*.bsor;*.bsortemp;*.zip"))], w!("Open replay files (a .bsor and its map's .zip)")),
            FileDialog::StartReplays => open(true, &[filter(w!("Replays, map zips, playlists (*.bsor, *.bsortemp, *.zip, *.bplist, *.bsorlist)"), w!("*.bsor;*.bsortemp;*.zip;*.bplist;*.bsorlist")), map_folder], w!("Open a replay, a map or a playlist")),
            FileDialog::StartMaps => open(true, &[filter(w!("Map zips (*.zip)"), w!("*.zip")), map_folder], w!("Open a map")),
        };
        CoUninitialize();
        result.unwrap_or_default()
    }
}

#[cfg(windows)]
fn folder_dialog() -> Option<std::path::PathBuf> {
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows::Win32::UI::Shell::{
        FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
    };
    // SAFETY: COM on this thread (STA, as the dialog wants), released at the end; the path string freed after copying
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_err() {
            return None;
        }
        let result = (|| -> windows::core::Result<std::path::PathBuf> {
            let dialog: IFileOpenDialog =
                CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            let options = dialog.GetOptions()?;
            dialog.SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM)?;
            dialog.SetTitle(windows::core::w!(
                "A map's folder, CustomLevels or CustomWIPLevels"
            ))?;
            dialog.Show(None)?;
            let item = dialog.GetResult()?;
            let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = name.to_string().map_err(|_| windows::core::Error::empty());
            CoTaskMemFree(Some(name.0 as *const _));
            Ok(std::path::PathBuf::from(path?))
        })();
        CoUninitialize();
        result.ok()
    }
}

#[cfg(target_os = "macos")]
fn folder_panel(tx: std::sync::mpsc::Sender<Option<std::path::PathBuf>>) {
    use objc2_app_kit::{NSModalResponse, NSModalResponseOK, NSOpenPanel};
    use objc2_foundation::NSString;
    let Some(mtm) = objc2::MainThreadMarker::new() else {
        let _ = tx.send(None);
        return;
    };
    let panel = NSOpenPanel::openPanel(mtm);
    panel.setCanChooseDirectories(true);
    panel.setCanChooseFiles(false);
    panel.setAllowsMultipleSelection(false);
    panel.setMessage(Some(&NSString::from_str(
        "A map's folder, CustomLevels or CustomWIPLevels",
    )));
    // --dialog-proof: no panel shown, the given folder as its answer
    if let Some(answer) = dialog_proof() {
        log_panel("folder", "MapsFolder", &panel, Some(&panel), &answer);
        let urls: Vec<objc2::rc::Retained<objc2_foundation::NSURL>> = answer
            .iter()
            .map(|p| {
                objc2_foundation::NSURL::fileURLWithPath(&NSString::from_str(&p.to_string_lossy()))
            })
            .collect();
        let _ = tx.send(url_paths(&urls).into_iter().next());
        return;
    }
    let tx = std::sync::Mutex::new(Some(tx));
    let answered = panel.clone();
    let handler = block2::RcBlock::new(move |response: NSModalResponse| {
        let path = (response == NSModalResponseOK)
            .then(|| answered.URLs().firstObject())
            .flatten()
            .and_then(|url| url.path())
            .map(|p| std::path::PathBuf::from(p.to_string()));
        if let Some(tx) = tx.lock().ok().and_then(|mut t| t.take()) {
            let _ = tx.send(path);
        }
    });
    panel.beginWithCompletionHandler(&handler);
}

#[cfg(not(any(windows, target_vendor = "apple", target_os = "linux")))]
fn folder_dialog() -> Option<std::path::PathBuf> {
    None
}

#[cfg(windows)]
mod shell {
    #[link(name = "shell32")]
    extern "system" {
        pub fn ShellExecuteW(
            hwnd: isize,
            op: *const u16,
            file: *const u16,
            params: *const u16,
            dir: *const u16,
            show: i32,
        ) -> isize;
    }
    #[link(name = "advapi32")]
    extern "system" {
        pub fn RegGetValueW(
            key: isize,
            sub: *const u16,
            value: *const u16,
            flags: u32,
            kind: *mut u32,
            data: *mut u16,
            bytes: *mut u32,
        ) -> i32;
    }
    pub const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
    pub const RRF_RT_REG_SZ: u32 = 0x2;
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// An https link in the user's browser.
#[cfg(windows)]
pub fn open_url(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    let (op, file) = (wide("open"), wide(url));
    // SAFETY: NUL-terminated wide strings that live through the call
    unsafe {
        shell::ShellExecuteW(
            0,
            op.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        );
    }
}

/// Through `open`, its process waited for on a thread.
#[cfg(target_os = "macos")]
pub fn open_url(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    if let Ok(mut child) = std::process::Command::new("/usr/bin/open").arg(url).spawn() {
        let _ = std::thread::Builder::new()
            .name("open".into())
            .spawn(move || child.wait());
    }
}

#[cfg(target_os = "linux")]
pub fn open_url(url: &str) {
    linux::open_url(url);
}

#[cfg(target_os = "ios")]
pub fn open_url(url: &str) {
    ios::open_url(url);
}

#[cfg(not(any(windows, target_os = "macos", target_os = "linux", target_os = "ios")))]
pub fn open_url(_url: &str) {}

/// GetCommandLineW: the scheme's `--url` link as written.
#[cfg(windows)]
pub fn raw_command_line() -> Option<String> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCommandLineW() -> *const u16;
    }
    // SAFETY: the process' own NUL-terminated command line, read up to its NUL
    unsafe {
        let p = GetCommandLineW();
        if p.is_null() {
            return None;
        }
        let n = (0..).take_while(|&i| *p.add(i) != 0).count();
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)))
    }
}

/// A Settings page (ms-settings:...) through the shell.
#[cfg(windows)]
pub fn open_settings(uri: &str) -> bool {
    if !uri.starts_with("ms-settings:") {
        return false;
    }
    let (op, file) = (wide("open"), wide(uri));
    // SAFETY: NUL-terminated wide strings that live through the call; > 32 is success
    unsafe {
        shell::ShellExecuteW(
            0,
            op.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        ) > 32
    }
}

/// A REG_SZ value under HKEY_CURRENT_USER (Steam's SteamPath).
#[cfg(windows)]
pub fn user_registry_text(sub: &str, value: &str) -> Option<String> {
    let (s, v) = (wide(sub), wide(value));
    let mut buf = vec![0u16; 1024];
    let mut bytes = (buf.len() * 2) as u32;
    // SAFETY: the buffer's size in bytes is passed; the value is NUL-terminated by RegGetValueW
    let r = unsafe {
        shell::RegGetValueW(
            shell::HKEY_CURRENT_USER,
            s.as_ptr(),
            v.as_ptr(),
            shell::RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buf.as_mut_ptr(),
            &mut bytes,
        )
    };
    if r != 0 {
        return None;
    }
    let n = (bytes as usize / 2).min(buf.len());
    let text = String::from_utf16_lossy(&buf[..n]);
    Some(text.trim_end_matches('\0').to_owned())
}

/// The files the system asked this app to open since the last frame (taken as dropped files).
#[cfg(target_vendor = "apple")]
static OPENED: std::sync::Mutex<Vec<PathBuf>> = std::sync::Mutex::new(Vec::new());

pub fn take_opened_files() -> Vec<PathBuf> {
    #[cfg(target_vendor = "apple")]
    {
        OPENED
            .lock()
            .map(|mut v| std::mem::take(&mut *v))
            .unwrap_or_default()
    }
    #[cfg(not(target_vendor = "apple"))]
    {
        Vec::new()
    }
}

/// The beatleader-replays:// links the system handed this app since the last frame.
#[cfg(target_vendor = "apple")]
static OPENED_URLS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn take_opened_urls() -> Vec<String> {
    #[cfg(target_vendor = "apple")]
    {
        OPENED_URLS
            .lock()
            .map(|mut v| std::mem::take(&mut *v))
            .unwrap_or_default()
    }
    #[cfg(not(target_vendor = "apple"))]
    {
        Vec::new()
    }
}

#[cfg(target_os = "macos")]
mod open_docs {
    use objc2::rc::Retained;
    use objc2::{define_class, msg_send, ClassType};
    use objc2_foundation::{NSAppleEventDescriptor, NSObject};

    /// keyDirectObject ('----'): the event's list of files.
    const DIRECT_OBJECT: u32 = 0x2d2d_2d2d;

    define_class!(
        // NSAppleEventManager calls the handlers on the main thread
        #[unsafe(super(NSObject))]
        #[name = "BsrOpenDocumentsHandler"]
        pub struct Handler;

        impl Handler {
            #[unsafe(method(handleOpen:withReply:))]
            fn handle_open(&self, event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
                // SAFETY: the event's direct object (a list of file URLs, or one), read as the selector documents
                let list: Option<Retained<NSAppleEventDescriptor>> = unsafe { msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT] };
                let mut paths = Vec::new();
                if let Some(list) = list {
                    let n = list.numberOfItems();
                    let items: Vec<Retained<NSAppleEventDescriptor>> = if n > 0 { (1..=n).filter_map(|i| list.descriptorAtIndex(i)).collect() } else { vec![list] };
                    for d in items {
                        if let Some(p) = d.fileURLValue().and_then(|u| u.path()) {
                            paths.push(std::path::PathBuf::from(p.to_string()));
                        }
                    }
                }
                println!("{}", serde_json::json!({"event": "openDocuments", "files": paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()}));
                if let Ok(mut o) = super::OPENED.lock() {
                    o.extend(paths);
                }
            }

            /// kInternetEventClass / kAEGetURL ('GURL' / 'GURL'): its direct object is the link's text.
            #[unsafe(method(handleGetURL:withReply:))]
            fn handle_get_url(&self, event: &NSAppleEventDescriptor, _reply: &NSAppleEventDescriptor) {
                // SAFETY: the event's direct object, a text descriptor, read as the selector documents
                let d: Option<Retained<NSAppleEventDescriptor>> = unsafe { msg_send![event, paramDescriptorForKeyword: DIRECT_OBJECT] };
                let url = d.and_then(|d| d.stringValue()).map(|s| s.to_string());
                println!("{}", serde_json::json!({"event": "getUrl", "link": url.as_deref().map(crate::instance::short)}));
                if let (Some(u), Ok(mut q)) = (url, super::OPENED_URLS.lock()) {
                    q.push(u);
                }
            }
        }
    );

    /// Installs the kCoreEventClass / kAEOpenDocuments ('aevt' / 'odoc') handler at the will-finish-launching
    /// notification: after NSApplication's own (which shows "cannot open files in this format" for winit's delegate,
    /// lacking application:openURLs:) and before the launch's own open-documents event.
    pub fn install() {
        use objc2_foundation::{NSAppleEventManager, NSNotification, NSNotificationCenter};
        let block = block2::RcBlock::new(|_n: std::ptr::NonNull<NSNotification>| {
            // SAFETY: a new handler object (kept for the process: the manager does not retain it); the selector takes
            // (event, reply) descriptors; the class and ID are the four-character codes
            unsafe {
                let handler: Retained<Handler> = msg_send![Handler::class(), new];
                let manager = NSAppleEventManager::sharedAppleEventManager();
                let _: () = msg_send![&*manager, setEventHandler: &*handler, andSelector: objc2::sel!(handleOpen:withReply:), forEventClass: 0x6165_7674u32, andEventID: 0x6f64_6f63u32];
                // 'GURL' / 'GURL': the app's links, on the same object
                let _: () = msg_send![&*manager, setEventHandler: &*handler, andSelector: objc2::sel!(handleGetURL:withReply:), forEventClass: 0x4755_524cu32, andEventID: 0x4755_524cu32];
                std::mem::forget(handler);
            }
            println!(
                "{}",
                serde_json::json!({"event": "openDocumentsHandler", "installed": true, "getUrl": true})
            );
        });
        // SAFETY: AppKit's constant notification name; the observer (kept for the process) runs the block on the
        // posting (main) thread
        unsafe {
            let observer = NSNotificationCenter::defaultCenter()
                .addObserverForName_object_queue_usingBlock(
                    Some(objc2_app_kit::NSApplicationWillFinishLaunchingNotification),
                    None,
                    None,
                    &block,
                );
            std::mem::forget(observer);
        }
    }
}

/// Finder's Open With and double-clicked files reach the app; call before the event loop runs.
#[cfg(target_os = "macos")]
pub fn install_open_documents() {
    open_docs::install();
}

/// The scene delegate's class, registered before UIKit looks it up.
#[cfg(target_os = "ios")]
pub fn install_open_documents() {
    ios::install();
}

#[cfg(not(target_vendor = "apple"))]
pub fn install_open_documents() {}

/// A read-only file mapping: a 55 MB CJK font costs only the pages its glyphs touch.
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
struct Mapped {
    ptr: *const u8,
    len: usize,
}

// SAFETY: a read-only mapping, never written; unmapped once, on drop
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
unsafe impl Send for Mapped {}
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
unsafe impl Sync for Mapped {}

#[cfg(any(target_vendor = "apple", target_os = "linux"))]
impl AsRef<[u8]> for Mapped {
    fn as_ref(&self) -> &[u8] {
        // SAFETY: the mapping holds `len` readable bytes until drop
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

#[cfg(any(target_vendor = "apple", target_os = "linux"))]
impl Drop for Mapped {
    fn drop(&mut self) {
        // SAFETY: the mapping made in map_file, with its length
        unsafe {
            libc::munmap(self.ptr as *mut libc::c_void, self.len);
        }
    }
}

/// A file mapped read-only, for egui's font data (the system's CJK fonts are 8-55 MB).
#[cfg(any(target_vendor = "apple", target_os = "linux"))]
pub fn map_file(path: &std::path::Path) -> Option<std::sync::Arc<dyn AsRef<[u8]> + Send + Sync>> {
    use std::os::fd::AsRawFd;
    let file = std::fs::File::open(path).ok()?;
    let len = usize::try_from(file.metadata().ok()?.len())
        .ok()
        .filter(|&l| l > 0)?;
    // SAFETY: a private read-only mapping of the whole open file; it stays valid after the descriptor closes
    let ptr = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            len,
            libc::PROT_READ,
            libc::MAP_PRIVATE,
            file.as_raw_fd(),
            0,
        )
    };
    if ptr == libc::MAP_FAILED {
        return None;
    }
    Some(std::sync::Arc::new(Mapped {
        ptr: ptr as *const u8,
        len,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Mac's panels ask for what Windows' dialogs do.
    #[test]
    fn panels_as_the_dialogs() {
        use FileDialog as F;
        let all = [
            F::OpenReplays,
            F::ImportSettings,
            F::ExportSettings,
            F::ImportHsv,
            F::ExportHsv,
            F::OpenPlaylist,
            F::HitSound,
            F::StartReplays,
            F::StartMaps,
        ];
        for k in all {
            let s = panel_spec(k, "");
            assert!(
                !s.title.is_empty() && !s.types.is_empty() && s.files,
                "{k:?}"
            );
            assert_eq!(
                s.save,
                matches!(k, F::ExportSettings | F::ExportHsv),
                "{k:?}"
            );
            assert_eq!(s.name.is_some(), s.save, "{k:?}");
        }
        let start = panel_spec(F::StartReplays, "");
        assert!(
            start.dirs
                && start.multiple
                && ["bsor", "bsortemp", "zip", "bplist", "bsorlist"]
                    .iter()
                    .all(|t| start.types.contains(t))
        );
        assert!(panel_spec(F::StartMaps, "").dirs);
        assert_eq!(panel_spec(F::HitSound, "").types, &["mp3", "wav", "ogg"]);
        assert_eq!(
            panel_spec(F::ExportHsv, "Mine.json").name.as_deref(),
            Some("Mine.json")
        );
        assert_eq!(
            panel_spec(F::ExportSettings, "").name.as_deref(),
            Some("web-replays-settings.json")
        );
    }
}
