//! File types and the link scheme with the system: .bsor (+ .bsortemp) and .bsorlist claimed as the default where
//! nothing else holds them, .bplist only for "Open with" (the mod managers hold it), the beatleader-replays: links.
//! Windows and Linux register per user after the user's yes, and Remove takes away only what Set up wrote; macOS
//! registers by the bundle's Info.plist.
//!   - Windows: HKCU\Software\Classes, Capabilities and RegisteredApplications; every key Set up creates carries the
//!     marker value `BeatLeaderReplays = <exe>`, and Remove deletes only marked keys and its own values. "Make default"
//!     opens Settings: the choice is the user's (UserChoice is hash-protected).
//!   - Linux: the desktop entry, the MIME package, the icon, `xdg-mime default`; a manifest of what was written.
//!   - macOS: the state from LaunchServices, "Make default" through NSWorkspace (macOS 12+, only on the user's click).

use std::path::PathBuf;

#[cfg_attr(not(windows), allow(dead_code))]
pub const APP_NAME: &str = "BeatLeader Replays";
#[cfg_attr(target_os = "linux", allow(dead_code))]
pub const SCHEME: &str = bsr_shell::deeplink::SCHEME;

/// One row of the Files tab's "Files and links".
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub what: &'static str,
    pub state: String,
    pub here: bool,
}

/// What the system holds now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    /// Set up / Remove exist on this system (Windows, Linux); macOS registers by the bundle.
    pub managed: bool,
    /// Set up was done (by any copy).
    pub registered: bool,
    /// The copy the registration points at; `other_copy`: another one that exists.
    pub registered_exe: Option<String>,
    pub other_copy: bool,
    /// This copy (the AppImage's file on Linux, the bundle on macOS).
    pub exe: String,
    pub rows: Vec<Row>,
    /// Make default's own words on this system (Windows 10's steps, macOS 11).
    pub note: String,
}

/// This copy's program as the system starts it: the AppImage's file (APPIMAGE) on Linux, else the executable.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn this_exe() -> PathBuf {
    #[cfg(target_os = "linux")]
    if let Some(p) = std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .filter(|p| p.is_file())
    {
        return p;
    }
    std::env::current_exe().unwrap_or_default()
}

/// The registered commands' switches before `--open` / `--url`: the instance's name when it is not the real one.
pub fn instance_switch(instance: Option<&str>) -> String {
    match instance.filter(|n| *n != "default") {
        Some(n) => format!("--instance-name {n} "),
        None => String::new(),
    }
}

/// --register / --unregister / --assoc-state: the result as an event; returns the exit code.
pub fn command(cmd: &str, instance: Option<&str>) -> i32 {
    let r = match cmd {
        "register" => set_up(instance, false),
        "unregister" => remove(),
        _ => Ok(String::new()),
    };
    let s = state(instance);
    let rows: Vec<serde_json::Value> = s
        .rows
        .iter()
        .map(|r| serde_json::json!([r.what, r.state, r.here]))
        .collect();
    println!(
        "{}",
        serde_json::json!({"event": "assoc", "command": cmd, "ok": r.is_ok(), "result": r.as_ref().map_or_else(|e| e.clone(), |o| o.clone()), "registered": s.registered, "registeredExe": s.registered_exe, "exe": s.exe, "rows": rows})
    );
    i32::from(r.is_err())
}

// ---- Windows ----

#[cfg(windows)]
pub use win::{make_default, remove, set_up, startup_check, state};

/// (ProgID, the type's name, extensions it takes as their default where free, extensions it is only an "Open with" for).
#[cfg_attr(not(windows), allow(dead_code))]
pub const WIN_TYPES: [(&str, &str, &[&str], &[&str]); 3] = [
    (
        "BeatLeaderReplays.bsor.1",
        "Beat Saber replay",
        &[".bsor"],
        &[".bsortemp"],
    ),
    (
        "BeatLeaderReplays.bsorlist.1",
        "BeatLeader replay playlist",
        &[".bsorlist"],
        &[],
    ),
    (
        "BeatLeaderReplays.bplist.1",
        "Beat Saber playlist",
        &[],
        &[".bplist"],
    ),
];
#[cfg_attr(not(windows), allow(dead_code))]
pub const WIN_URL_PROGID: &str = "BeatLeaderReplays.url.1";
/// The marker value on every key Set up creates.
#[cfg_attr(not(windows), allow(dead_code))]
pub const WIN_MARK: &str = "BeatLeaderReplays";
#[cfg_attr(not(windows), allow(dead_code))]
pub const WIN_CAPABILITIES: &str = "Software\\BeatLeader\\Replays\\Capabilities";

/// The commands Windows runs: `"<exe>" --open "%1"` (files), `"<exe>" --url "%1"` (links), the icon.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn win_commands(exe: &str, instance: Option<&str>) -> (String, String, String) {
    let sw = instance_switch(instance);
    (
        format!("\"{exe}\" {sw}--open \"%1\""),
        format!("\"{exe}\" {sw}--url \"%1\""),
        format!("\"{exe}\",0"),
    )
}

#[cfg(windows)]
mod win {
    use super::{
        instance_switch, this_exe, win_commands, Row, State, APP_NAME, SCHEME, WIN_CAPABILITIES,
        WIN_MARK, WIN_TYPES, WIN_URL_PROGID,
    };
    use std::ffi::c_void;

    #[link(name = "advapi32")]
    extern "system" {
        fn RegCreateKeyExW(
            key: isize,
            sub: *const u16,
            reserved: u32,
            class: *const u16,
            options: u32,
            sam: u32,
            security: *const c_void,
            result: *mut isize,
            disposition: *mut u32,
        ) -> i32;
        fn RegOpenKeyExW(
            key: isize,
            sub: *const u16,
            options: u32,
            sam: u32,
            result: *mut isize,
        ) -> i32;
        fn RegSetValueExW(
            key: isize,
            name: *const u16,
            reserved: u32,
            kind: u32,
            data: *const u8,
            size: u32,
        ) -> i32;
        fn RegQueryValueExW(
            key: isize,
            name: *const u16,
            reserved: *mut u32,
            kind: *mut u32,
            data: *mut u8,
            size: *mut u32,
        ) -> i32;
        fn RegDeleteValueW(key: isize, name: *const u16) -> i32;
        fn RegDeleteTreeW(key: isize, sub: *const u16) -> i32;
        fn RegDeleteKeyW(key: isize, sub: *const u16) -> i32;
        fn RegQueryInfoKeyW(
            key: isize,
            class: *mut u16,
            class_len: *mut u32,
            reserved: *mut u32,
            subkeys: *mut u32,
            max_sub: *mut u32,
            max_class: *mut u32,
            values: *mut u32,
            max_value_name: *mut u32,
            max_value: *mut u32,
            security: *mut u32,
            written: *mut c_void,
        ) -> i32;
        fn RegEnumKeyExW(
            key: isize,
            index: u32,
            name: *mut u16,
            name_len: *mut u32,
            reserved: *mut u32,
            class: *mut u16,
            class_len: *mut u32,
            written: *mut c_void,
        ) -> i32;
        fn RegCloseKey(key: isize) -> i32;
    }
    #[link(name = "shell32")]
    extern "system" {
        fn SHChangeNotify(event: i32, flags: u32, a: *const c_void, b: *const c_void);
    }
    #[link(name = "shlwapi")]
    extern "system" {
        fn AssocQueryStringW(
            flags: u32,
            what: u32,
            assoc: *const u16,
            extra: *const u16,
            out: *mut u16,
            len: *mut u32,
        ) -> i32;
    }

    const HKCU: isize = 0x8000_0001u32 as i32 as isize;
    const HKLM: isize = 0x8000_0002u32 as i32 as isize;
    const KEY_RW: u32 = 0x2_0019 | 0x2_0006;
    const KEY_READ: u32 = 0x2_0019;
    const REG_NONE: u32 = 0;
    const REG_SZ: u32 = 1;
    const CREATED_NEW: u32 = 1;
    const CLASSES: &str = "Software\\Classes";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// An open key, closed on drop.
    struct Key(isize);

    impl Drop for Key {
        fn drop(&mut self) {
            // SAFETY: a key this process opened
            unsafe { RegCloseKey(self.0) };
        }
    }

    impl Key {
        fn open(root: isize, path: &str, sam: u32) -> Option<Key> {
            let p = wide(path);
            let mut h = 0isize;
            // SAFETY: the path lives through the call; the handle written on success
            (unsafe { RegOpenKeyExW(root, p.as_ptr(), 0, sam, &mut h) } == 0).then_some(Key(h))
        }

        /// The key made or opened; true when it was made now.
        fn create(path: &str) -> Result<(Key, bool), String> {
            let p = wide(path);
            let mut h = 0isize;
            let mut disp = 0u32;
            // SAFETY: the path lives through the call; the handle and the disposition written on success
            let r = unsafe {
                RegCreateKeyExW(
                    HKCU,
                    p.as_ptr(),
                    0,
                    std::ptr::null(),
                    0,
                    KEY_RW,
                    std::ptr::null(),
                    &mut h,
                    &mut disp,
                )
            };
            if r != 0 {
                return Err(format!("HKCU\\{path}: error {r}"));
            }
            Ok((Key(h), disp == CREATED_NEW))
        }

        fn set(&self, name: &str, value: &str) -> Result<(), String> {
            let n = wide(name);
            let v = wide(value);
            // SAFETY: the name and the NUL-terminated value (its size in bytes) live through the call; "" sets (Default)
            let r = unsafe {
                RegSetValueExW(
                    self.0,
                    if name.is_empty() {
                        std::ptr::null()
                    } else {
                        n.as_ptr()
                    },
                    0,
                    REG_SZ,
                    v.as_ptr().cast(),
                    (v.len() * 2) as u32,
                )
            };
            if r == 0 {
                Ok(())
            } else {
                Err(format!("{name}: error {r}"))
            }
        }

        fn set_none(&self, name: &str) -> Result<(), String> {
            let n = wide(name);
            // SAFETY: the name lives through the call; no data
            let r = unsafe { RegSetValueExW(self.0, n.as_ptr(), 0, REG_NONE, std::ptr::null(), 0) };
            if r == 0 {
                Ok(())
            } else {
                Err(format!("{name}: error {r}"))
            }
        }

        /// A value's text (REG_SZ / REG_EXPAND_SZ), "" for REG_NONE; None when absent.
        fn get(&self, name: &str) -> Option<String> {
            let n = wide(name);
            let np = if name.is_empty() {
                std::ptr::null()
            } else {
                n.as_ptr()
            };
            let mut kind = 0u32;
            let mut size = 0u32;
            // SAFETY: the size asked first, then the value read into a buffer of that size
            unsafe {
                if RegQueryValueExW(
                    self.0,
                    np,
                    std::ptr::null_mut(),
                    &mut kind,
                    std::ptr::null_mut(),
                    &mut size,
                ) != 0
                {
                    return None;
                }
                let mut buf = vec![0u16; (size as usize).div_ceil(2) + 1];
                let mut size2 = (buf.len() * 2) as u32;
                if RegQueryValueExW(
                    self.0,
                    np,
                    std::ptr::null_mut(),
                    &mut kind,
                    buf.as_mut_ptr().cast(),
                    &mut size2,
                ) != 0
                {
                    return None;
                }
                if kind != 1 && kind != 2 {
                    return Some(String::new());
                }
                let n = (size2 as usize / 2).min(buf.len());
                Some(
                    String::from_utf16_lossy(&buf[..n])
                        .trim_end_matches('\0')
                        .to_owned(),
                )
            }
        }

        fn delete_value(&self, name: &str) -> bool {
            let n = wide(name);
            // SAFETY: the name lives through the call; "" deletes (Default)
            unsafe {
                RegDeleteValueW(
                    self.0,
                    if name.is_empty() {
                        std::ptr::null()
                    } else {
                        n.as_ptr()
                    },
                ) == 0
            }
        }

        /// (subkeys, values)
        fn counts(&self) -> (u32, u32) {
            let (mut subkeys, mut values) = (0u32, 0u32);
            let n = std::ptr::null_mut();
            // SAFETY: only the two counts asked
            unsafe {
                RegQueryInfoKeyW(
                    self.0,
                    n,
                    n.cast(),
                    n.cast(),
                    &mut subkeys,
                    n.cast(),
                    n.cast(),
                    &mut values,
                    n.cast(),
                    n.cast(),
                    n.cast(),
                    n.cast(),
                )
            };
            (subkeys, values)
        }

        /// The subkeys' names.
        fn subkeys(&self) -> Vec<String> {
            let mut names = Vec::new();
            // a key name is at most 255 characters
            let mut buf = [0u16; 256];
            for i in 0.. {
                let mut len = buf.len() as u32;
                let n: *mut c_void = std::ptr::null_mut();
                // SAFETY: the buffer's length in characters passed; the name written without its NUL
                if unsafe {
                    RegEnumKeyExW(
                        self.0,
                        i,
                        buf.as_mut_ptr(),
                        &mut len,
                        n.cast(),
                        n.cast(),
                        n.cast(),
                        n,
                    )
                } != 0
                {
                    break;
                }
                names.push(String::from_utf16_lossy(
                    &buf[..(len as usize).min(buf.len())],
                ));
            }
            names
        }
    }

    fn marked(path: &str) -> Option<String> {
        Key::open(HKCU, path, KEY_READ)?.get(WIN_MARK)
    }

    fn delete_tree(path: &str) -> bool {
        let p = wide(path);
        // SAFETY: the path lives through the calls. RegDeleteTreeW with a subkey deletes the key itself too;
        // RegDeleteKeyW only if it is still there
        unsafe {
            RegDeleteTreeW(HKCU, p.as_ptr()) == 0
                && (Key::open(HKCU, path, KEY_READ).is_none()
                    || RegDeleteKeyW(HKCU, p.as_ptr()) == 0)
        }
    }

    fn delete_key(path: &str) -> bool {
        let p = wide(path);
        // SAFETY: the path lives through the call (a key without subkeys)
        unsafe { RegDeleteKeyW(HKCU, p.as_ptr()) == 0 }
    }

    /// A key of ours: made (or remade) with the marker; its values set.
    fn ours(path: &str, exe: &str, values: &[(&str, &str)]) -> Result<Key, String> {
        let (k, _) = Key::create(path)?;
        k.set(WIN_MARK, exe)?;
        for (n, v) in values {
            k.set(n, v)?;
        }
        Ok(k)
    }

    fn notify() {
        // SAFETY: SHCNE_ASSOCCHANGED with SHCNF_IDLIST and no items (Default Programs' required notification)
        unsafe { SHChangeNotify(0x0800_0000, 0, std::ptr::null(), std::ptr::null()) };
    }

    fn exe_name(exe: &str) -> String {
        std::path::Path::new(exe)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "bsr-app.exe".into())
    }

    pub fn set_up(instance: Option<&str>, _bplist_default: bool) -> Result<String, String> {
        let exe = this_exe().display().to_string();
        let (open, url, icon) = win_commands(&exe, instance);
        let mut done = Vec::new();
        // the ProgIDs (the fa-progids form Vendor.Component.Version)
        for (progid, name, _, _) in WIN_TYPES {
            let base = format!("{CLASSES}\\{progid}");
            ours(&base, &exe, &[("", name), ("FriendlyTypeName", name)])?;
            ours(&format!("{base}\\DefaultIcon"), &exe, &[("", &icon)])?;
            ours(
                &format!("{base}\\shell\\open\\command"),
                &exe,
                &[("", &open)],
            )?;
            done.push(progid);
        }
        let ub = format!("{CLASSES}\\{WIN_URL_PROGID}");
        let u = ours(
            &ub,
            &exe,
            &[
                ("", "BeatLeader Replays link"),
                ("FriendlyTypeName", "BeatLeader Replays link"),
            ],
        )?;
        u.set("URL Protocol", "")?;
        ours(&format!("{ub}\\DefaultIcon"), &exe, &[("", &icon)])?;
        ours(&format!("{ub}\\shell\\open\\command"), &exe, &[("", &url)])?;
        // the extensions: Open with for all, the default where none is set (or it is ours already)
        for (progid, _, defaults, open_with) in WIN_TYPES {
            for ext in defaults.iter().chain(open_with.iter()) {
                let path = format!("{CLASSES}\\{ext}");
                let (k, made) = Key::create(&path)?;
                if made {
                    k.set(WIN_MARK, &exe)?;
                }
                if defaults.contains(ext) {
                    let current = k.get("").unwrap_or_default();
                    if current.is_empty() || current.starts_with("BeatLeaderReplays.") {
                        k.set("", progid)?;
                    }
                    if made && *ext == ".bsor" {
                        k.set("Content Type", "application/x-bsor")?;
                    }
                }
                let (o, _) = Key::create(&format!("{path}\\OpenWithProgids"))?;
                o.set_none(progid)?;
            }
        }
        // the scheme: ours, unless another program holds it
        let sp = format!("{CLASSES}\\{SCHEME}");
        let other = Key::open(HKCU, &sp, KEY_READ)
            .filter(|k| k.get(WIN_MARK).is_none())
            .and_then(|k| Key::open(k.0, "shell\\open\\command", KEY_READ).and_then(|c| c.get("")));
        if let Some(cmd) = &other {
            done.push("(the scheme is another program's)");
            eprintln!("assoc: {SCHEME}: held by another program: {cmd}");
        } else {
            let s = ours(&sp, &exe, &[("", "URL:BeatLeader Replays link")])?;
            s.set("URL Protocol", "")?;
            ours(&format!("{sp}\\DefaultIcon"), &exe, &[("", &icon)])?;
            ours(&format!("{sp}\\shell\\open\\command"), &exe, &[("", &url)])?;
        }
        // Applications\<exe>: the app in "Open with" by its name
        let ap = format!("{CLASSES}\\Applications\\{}", exe_name(&exe));
        ours(&ap, &exe, &[("FriendlyAppName", APP_NAME)])?;
        let (st, _) = Key::create(&format!("{ap}\\SupportedTypes"))?;
        for (_, _, d, o) in WIN_TYPES {
            for ext in d.iter().chain(o.iter()) {
                st.set(ext, "")?;
            }
        }
        ours(&format!("{ap}\\shell\\open\\command"), &exe, &[("", &open)])?;
        // Capabilities + RegisteredApplications: Settings' Default apps lists the app
        for parent in ["Software\\BeatLeader", "Software\\BeatLeader\\Replays"] {
            let (k, made) = Key::create(parent)?;
            if made {
                k.set(WIN_MARK, &exe)?;
            }
        }
        ours(
            WIN_CAPABILITIES,
            &exe,
            &[
                ("ApplicationName", APP_NAME),
                (
                    "ApplicationDescription",
                    "Watch BeatLeader replays and preview Beat Saber maps",
                ),
                ("ApplicationIcon", &icon),
            ],
        )?;
        let (fa, _) = Key::create(&format!("{WIN_CAPABILITIES}\\FileAssociations"))?;
        for (progid, _, d, o) in WIN_TYPES {
            for ext in d.iter().chain(o.iter()) {
                fa.set(ext, progid)?;
            }
        }
        let (ua, _) = Key::create(&format!("{WIN_CAPABILITIES}\\UrlAssociations"))?;
        ua.set(SCHEME, WIN_URL_PROGID)?;
        let (ra, _) = Key::create("Software\\RegisteredApplications")?;
        ra.set(APP_NAME, WIN_CAPABILITIES)?;
        notify();
        Ok(format!(
            "set up for {exe} ({}): {}",
            instance_switch(instance).trim(),
            done.join(", ")
        ))
    }

    pub fn remove() -> Result<String, String> {
        let mut gone = Vec::new();
        for (progid, _, d, o) in WIN_TYPES {
            for ext in d.iter().chain(o.iter()) {
                let path = format!("{CLASSES}\\{ext}");
                if marked(&path).is_some() {
                    if delete_tree(&path) {
                        gone.push(ext.to_string());
                    }
                    continue;
                }
                let Some(k) = Key::open(HKCU, &path, KEY_RW) else {
                    continue;
                };
                if k.get("").as_deref() == Some(progid) {
                    k.delete_value("");
                }
                if let Some(o) = Key::open(k.0, "OpenWithProgids", KEY_RW) {
                    if o.delete_value(progid) {
                        gone.push(format!("{ext}\\OpenWithProgids\\{progid}"));
                    }
                    if o.counts() == (0, 0) {
                        drop(o);
                        delete_key(&format!("{path}\\OpenWithProgids"));
                    }
                }
            }
        }
        let mut keys: Vec<String> = WIN_TYPES
            .iter()
            .map(|t| format!("{CLASSES}\\{}", t.0))
            .collect();
        keys.push(format!("{CLASSES}\\{WIN_URL_PROGID}"));
        keys.push(format!("{CLASSES}\\{SCHEME}"));
        // Applications\<exe> of every copy that ran Set up, whatever its file name
        let apps = format!("{CLASSES}\\Applications");
        if let Some(a) = Key::open(HKCU, &apps, KEY_READ) {
            keys.extend(a.subkeys().into_iter().map(|n| format!("{apps}\\{n}")));
        }
        keys.push(WIN_CAPABILITIES.to_owned());
        for k in keys {
            if marked(&k).is_some() && delete_tree(&k) {
                gone.push(k);
            }
        }
        for parent in ["Software\\BeatLeader\\Replays", "Software\\BeatLeader"] {
            let empty = Key::open(HKCU, parent, KEY_READ).is_some_and(|k| k.counts() == (0, 1));
            if marked(parent).is_some() && empty && delete_key(parent) {
                gone.push(parent.to_owned());
            }
        }
        if let Some(ra) = Key::open(HKCU, "Software\\RegisteredApplications", KEY_RW) {
            if ra.get(APP_NAME).as_deref() == Some(WIN_CAPABILITIES) && ra.delete_value(APP_NAME) {
                gone.push(format!("RegisteredApplications\\{APP_NAME}"));
            }
        }
        notify();
        Ok(format!("removed: {}", gone.join(", ")))
    }

    /// AssocQueryStringW (UserChoice included): the program a type or scheme opens with.
    fn assoc_query(what: &str, kind: u32) -> Option<String> {
        let w = wide(what);
        let mut buf = vec![0u16; 1024];
        let mut len = buf.len() as u32;
        // ASSOCF_INIT_IGNOREUNKNOWN: no "OpenWith.exe" for a type nothing holds
        // SAFETY: the buffer's length in characters passed; the text NUL-terminated by the call
        let r = unsafe {
            AssocQueryStringW(
                0x400,
                kind,
                w.as_ptr(),
                std::ptr::null(),
                buf.as_mut_ptr(),
                &mut len,
            )
        };
        if r != 0 {
            return None;
        }
        let n = (len as usize).saturating_sub(1).min(buf.len());
        Some(String::from_utf16_lossy(&buf[..n])).filter(|s| !s.is_empty())
    }

    pub fn state(_instance: Option<&str>) -> State {
        let exe = this_exe().display().to_string();
        let registered_exe = marked(&format!("{CLASSES}\\{}", WIN_TYPES[0].0));
        let other_copy = registered_exe
            .as_ref()
            .is_some_and(|r| !r.eq_ignore_ascii_case(&exe) && std::path::Path::new(r).is_file());
        let mut rows = Vec::new();
        for what in [".bsor", ".bsortemp", ".bsorlist", ".bplist", SCHEME] {
            let program = assoc_query(what, 2);
            let here = program
                .as_ref()
                .is_some_and(|p| p.eq_ignore_ascii_case(&exe));
            let state = match (&program, here) {
                (_, true) => "Opens here".to_owned(),
                (Some(_), false) => format!(
                    "Opens with {}",
                    assoc_query(what, 4).or(program.clone()).unwrap_or_default()
                ),
                (None, _) => "Not set up".to_owned(),
            };
            rows.push(Row {
                what: if what == SCHEME { "links" } else { what },
                state,
                here,
            });
        }
        let note = if windows_build() >= 22000 {
            String::new()
        } else {
            "Windows 10: in Settings, Choose defaults by file type, then .bsor: BeatLeader Replays (or in Explorer: a .bsor's Open with, Choose another app, BeatLeader Replays, Always).".into()
        };
        State {
            managed: true,
            registered: registered_exe.is_some(),
            registered_exe,
            other_copy,
            exe,
            rows,
            note,
        }
    }

    fn windows_build() -> u32 {
        Key::open(
            HKLM,
            "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
            KEY_READ,
        )
        .and_then(|k| k.get("CurrentBuildNumber"))
        .and_then(|b| b.parse().ok())
        .unwrap_or(0)
    }

    /// Settings at the app's own Default apps page (Windows 11: registeredAppUser, the RegisteredApplications value's
    /// name; Windows 10: the Default apps page and the steps in the note).
    pub fn make_default(_bplist: bool) -> Result<String, String> {
        let uri = if windows_build() >= 22000 {
            "ms-settings:defaultapps?registeredAppUser=BeatLeader%20Replays"
        } else {
            "ms-settings:defaultapps"
        };
        if crate::platform::open_settings(uri) {
            Ok(format!("opened {uri}"))
        } else {
            Err(format!("{uri} did not open"))
        }
    }

    /// At the start: a registration whose program no longer exists (the zip extracted elsewhere, the old folder gone)
    /// moves to this copy, silently but for the notice.
    pub fn startup_check(instance: Option<&str>) -> Option<String> {
        let reg = marked(&format!("{CLASSES}\\{}", WIN_TYPES[0].0))?;
        let exe = this_exe().display().to_string();
        if reg.eq_ignore_ascii_case(&exe) || std::path::Path::new(&reg).is_file() {
            return None;
        }
        set_up(instance, false)
            .ok()
            .map(|_| format!("Files and links now open this copy (the set-up one, {reg}, is gone)"))
    }
}

// ---- Linux ----

#[cfg(target_os = "linux")]
pub use lin::{make_default, remove, set_up, startup_check, state};

/// The desktop entry's file name.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const DESKTOP_ID: &str = "com.beatleader.replay.desktop";
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const MIME_TYPES: [&str; 4] = [
    "application/x-bsor",
    "application/x-bsorlist",
    "application/x-bplist",
    "x-scheme-handler/beatleader-replays",
];
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const MARK_KEY: &str = "X-BeatLeader-Replays-Registered";

/// A path as one word of a desktop entry's Exec (`%` doubled; quoted only when it holds one of the spec's reserved
/// characters: `"`, `` ` ``, `$` and `\` then escaped inside the quotes, then the string escape of `\`). Unquoted where
/// it can be: xdg-utils' generic xdg-open takes Exec's first word as it is, quotes included.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn exec_quote(path: &str) -> String {
    if !path.chars().any(|c| " \t\n\"'\\><~|&;$*?#()`".contains(c)) {
        return path.replace('%', "%%");
    }
    let mut q = String::from("\"");
    for c in path.chars() {
        match c {
            '"' | '`' | '$' => {
                q.push_str("\\\\");
                q.push(c);
            }
            '\\' => q.push_str("\\\\\\\\"),
            '%' => q.push_str("%%"),
            c => q.push(c),
        }
    }
    q.push('"');
    q
}

/// The desktop entry Set up writes (the AppImage's own entry with the program's absolute path and the marker).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn desktop_entry(exe: &str, instance: Option<&str>, version: &str) -> String {
    let try_exec = exe.replace('\\', "\\\\");
    format!(
        "[Desktop Entry]\nType=Application\nName=BeatLeader Replays\nGenericName=Beat Saber replay viewer\nComment=Watch BeatLeader replays and preview Beat Saber maps\nExec={} {}--open %U\nTryExec={try_exec}\nIcon=com.beatleader.replay\nTerminal=false\nCategories=Game;\nKeywords=Beat Saber;BeatLeader;replay;bsor;\nMimeType={};\nStartupWMClass=com.beatleader.replay\n{MARK_KEY}={version}\n",
        exec_quote(exe),
        instance_switch(instance),
        MIME_TYPES.join(";")
    )
}

/// The shared-mime-info package: the three file types (the replay's magic: 0x442d3d69 little-endian).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const MIME_PACKAGE: &str = include_str!("../linux/com.beatleader.replay.xml");

/// mimeapps.list without the lines that name `desktop_id` as a default (a key whose values were only ours goes; a list
/// keeps its other values); every other line as it was.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn mimeapps_without(text: &str, desktop_id: &str) -> String {
    let mut out = String::new();
    let mut section = String::new();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            section = t.to_owned();
        } else if section == "[Default Applications]" || section == "[Added Associations]" {
            if let Some((k, v)) = t.split_once('=') {
                if v.split(';').any(|x| x.trim() == desktop_id) {
                    let rest: Vec<&str> = v
                        .split(';')
                        .map(str::trim)
                        .filter(|x| !x.is_empty() && *x != desktop_id)
                        .collect();
                    if !rest.is_empty() {
                        out.push_str(&format!("{}={};\n", k.trim(), rest.join(";")));
                    }
                    continue;
                }
            }
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// mimeapps.list's default for a type ([Default Applications], the first entry).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn mimeapps_default(text: &str, mime: &str) -> Option<String> {
    let mut in_defaults = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_defaults = t == "[Default Applications]";
        } else if in_defaults {
            if let Some((k, v)) = t.split_once('=') {
                if k.trim() == mime {
                    return v
                        .split(';')
                        .map(str::trim)
                        .find(|x| !x.is_empty())
                        .map(str::to_owned);
                }
            }
        }
    }
    None
}

/// mimeapps.list with `desktop_id` as the default of `mimes` ([Default Applications] made when missing; xdg-mime's own
/// edit when it is absent).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn mimeapps_with(text: &str, desktop_id: &str, mimes: &[&str]) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let start = lines
        .iter()
        .position(|l| l.trim() == "[Default Applications]")
        .unwrap_or_else(|| {
            if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push("[Default Applications]".into());
            lines.len() - 1
        });
    let mut end = lines
        .iter()
        .enumerate()
        .skip(start + 1)
        .find(|(_, l)| l.trim().starts_with('['))
        .map_or(lines.len(), |(i, _)| i);
    for m in mimes {
        let entry = format!("{m}={desktop_id};");
        match (start + 1..end).find(|&i| {
            lines[i]
                .split_once('=')
                .is_some_and(|(k, _)| k.trim() == *m)
        }) {
            Some(i) => lines[i] = entry,
            None => {
                lines.insert(end, entry);
                end += 1;
            }
        }
    }
    let mut s = lines.join("\n");
    s.push('\n');
    s
}

#[cfg(target_os = "linux")]
mod lin {
    use super::{
        desktop_entry, mimeapps_default, mimeapps_with, mimeapps_without, this_exe, Row, State,
        DESKTOP_ID, MARK_KEY, MIME_PACKAGE, MIME_TYPES,
    };
    use std::path::{Path, PathBuf};

    fn base(var: &str, dflt: &str) -> Option<PathBuf> {
        std::env::var_os(var)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(dflt)))
    }

    struct Dirs {
        data: PathBuf,
        config: PathBuf,
    }

    fn dirs() -> Result<Dirs, String> {
        Ok(Dirs {
            data: base("XDG_DATA_HOME", ".local/share").ok_or("no HOME")?,
            config: base("XDG_CONFIG_HOME", ".config").ok_or("no HOME")?,
        })
    }

    fn manifest(d: &Dirs) -> PathBuf {
        d.config
            .join("beatleader-replays")
            .join("assoc-manifest.json")
    }

    /// A program on PATH (xdg-mime, update-mime-database, update-desktop-database).
    fn has(tool: &str) -> bool {
        std::env::var_os("PATH")
            .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(tool).is_file()))
    }

    fn run(tool: &str, args: &[&str]) -> Result<String, String> {
        let o = std::process::Command::new(tool)
            .args(args)
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| format!("{tool}: {e}"))?;
        if !o.status.success() {
            return Err(format!(
                "{tool} {}: {} {}",
                args.join(" "),
                o.status,
                String::from_utf8_lossy(&o.stderr).trim()
            ));
        }
        Ok(String::from_utf8_lossy(&o.stdout).trim().to_owned())
    }

    /// Another desktop entry for this app (an AppImage integration tool's copy: StartupWMClass=com.beatleader.replay).
    fn integrated(d: &Dirs) -> Option<String> {
        let dir = d.data.join("applications");
        std::fs::read_dir(&dir).ok()?.flatten().find_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if name == DESKTOP_ID || !name.ends_with(".desktop") {
                return None;
            }
            let t = std::fs::read_to_string(e.path()).ok()?;
            t.lines()
                .any(|l| l.trim() == "StartupWMClass=com.beatleader.replay")
                .then_some(name)
        })
    }

    fn write(path: &Path, bytes: &[u8], written: &mut Vec<String>) -> Result<(), String> {
        if let Some(p) = path.parent() {
            std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
        }
        std::fs::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        written.push(path.display().to_string());
        Ok(())
    }

    fn set_defaults(d: &Dirs, id: &str, mimes: &[&str]) -> Result<&'static str, String> {
        if has("xdg-mime") {
            let mut args = vec!["default", id];
            args.extend_from_slice(mimes);
            run("xdg-mime", &args)?;
            return Ok("xdg-mime");
        }
        let path = d.config.join("mimeapps.list");
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        std::fs::create_dir_all(&d.config).map_err(|e| e.to_string())?;
        std::fs::write(&path, mimeapps_with(&text, id, mimes))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Ok("mimeapps.list")
    }

    pub fn set_up(instance: Option<&str>, bplist_default: bool) -> Result<String, String> {
        let d = dirs()?;
        let exe = this_exe().display().to_string();
        // what existed before: Remove takes away only the folders Set up made; a second Set up keeps the first answer
        let old: serde_json::Value = std::fs::read_to_string(manifest(&d))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let had = |k: &str, p: PathBuf| old["had"][k].as_bool().unwrap_or_else(|| p.exists());
        let had = serde_json::json!({"mime": had("mime", d.data.join("mime")), "applications": had("applications", d.data.join("applications")), "icons": had("icons", d.data.join("icons")), "mimeapps": had("mimeapps", d.config.join("mimeapps.list"))});
        let mut written = Vec::new();
        let other = integrated(&d);
        let id = other.clone().unwrap_or_else(|| DESKTOP_ID.to_owned());
        if other.is_none() {
            write(
                &d.data.join("applications").join(DESKTOP_ID),
                desktop_entry(&exe, instance, &crate::applog::version()).as_bytes(),
                &mut written,
            )?;
        }
        write(
            &d.data
                .join("mime")
                .join("packages")
                .join("com.beatleader.replay.xml"),
            MIME_PACKAGE.as_bytes(),
            &mut written,
        )?;
        write(
            &d.data
                .join("icons")
                .join("hicolor")
                .join("128x128")
                .join("apps")
                .join("com.beatleader.replay.png"),
            include_bytes!("../../../web/assets/img/favicon-128.png"),
            &mut written,
        )?;
        let mut tools = Vec::new();
        let (mime_dir, apps_dir) = (
            d.data.join("mime").display().to_string(),
            d.data.join("applications").display().to_string(),
        );
        if has("update-mime-database") {
            run("update-mime-database", &[mime_dir.as_str()])?;
            tools.push("update-mime-database");
        }
        if has("update-desktop-database") && other.is_none() {
            run("update-desktop-database", &[apps_dir.as_str()])?;
            tools.push("update-desktop-database");
        }
        let mut mimes: Vec<&str> = vec![MIME_TYPES[0], MIME_TYPES[1], MIME_TYPES[3]];
        if bplist_default {
            mimes.push(MIME_TYPES[2]);
        }
        tools.push(set_defaults(&d, &id, &mimes)?);
        let m = serde_json::json!({"desktopId": id, "files": written, "defaults": mimes, "exe": exe, "integrated": other, "had": had});
        let mp = manifest(&d);
        let mut also = Vec::new();
        write(
            &mp,
            serde_json::to_string_pretty(&m)
                .unwrap_or_default()
                .as_bytes(),
            &mut also,
        )?;
        Ok(format!(
            "set up for {exe}: {} files, defaults by {} ({})",
            written.len(),
            id,
            tools.join(", ")
        ))
    }

    pub fn remove() -> Result<String, String> {
        let d = dirs()?;
        let mp = manifest(&d);
        let m: serde_json::Value = std::fs::read_to_string(&mp)
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        let mut gone = Vec::new();
        for f in m["files"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|f| f.as_str())
        {
            let p = PathBuf::from(f);
            // the desktop entry only with the marker: never another program's
            if p.file_name().is_some_and(|n| n == DESKTOP_ID)
                && !std::fs::read_to_string(&p)
                    .is_ok_and(|t| t.lines().any(|l| l.starts_with(MARK_KEY)))
            {
                continue;
            }
            if std::fs::remove_file(&p).is_ok() {
                gone.push(f.to_owned());
            }
        }
        let id = m["desktopId"].as_str().unwrap_or(DESKTOP_ID).to_owned();
        let ml = d.config.join("mimeapps.list");
        if let Ok(text) = std::fs::read_to_string(&ml) {
            let kept = mimeapps_without(&text, &id);
            if kept != text {
                std::fs::write(&ml, kept).map_err(|e| format!("{}: {e}", ml.display()))?;
                gone.push(format!("{} lines of {id}", ml.display()));
            }
        }
        let (mime_dir, apps_dir) = (
            d.data.join("mime").display().to_string(),
            d.data.join("applications").display().to_string(),
        );
        if has("update-mime-database") && d.data.join("mime").is_dir() {
            let _ = run("update-mime-database", &[mime_dir.as_str()]);
        }
        if has("update-desktop-database") && d.data.join("applications").is_dir() {
            let _ = run("update-desktop-database", &[apps_dir.as_str()]);
        }
        // the folders Set up made (absent before it), once nothing but the databases' own files is left in them: those
        // files (written by update-mime-database / update-desktop-database for our types), then the empty folders
        let had = |k: &str| m["had"][k].as_bool().unwrap_or(true);
        let mut remove_generated = |dir: PathBuf, files: &[&str]| {
            for f in files {
                if std::fs::remove_file(dir.join(f)).is_ok() {
                    gone.push(dir.join(f).display().to_string());
                }
            }
        };
        let mime = d.data.join("mime");
        if !had("mime")
            && std::fs::read_dir(mime.join("packages")).map_or(true, |mut r| r.next().is_none())
        {
            remove_generated(
                mime.clone(),
                &[
                    "aliases",
                    "generic-icons",
                    "globs",
                    "globs2",
                    "icons",
                    "magic",
                    "mime.cache",
                    "subclasses",
                    "treemagic",
                    "types",
                    "version",
                    "XMLnamespaces",
                ],
            );
            for sub in ["application", "packages"] {
                let _ = std::fs::remove_dir(mime.join(sub));
            }
            let _ = std::fs::remove_dir(&mime);
        }
        let apps = d.data.join("applications");
        let desktop_left = std::fs::read_dir(&apps).map_or(false, |r| {
            r.flatten()
                .any(|e| e.file_name().to_string_lossy().ends_with(".desktop"))
        });
        if !had("applications") && !desktop_left {
            remove_generated(apps.clone(), &["mimeinfo.cache"]);
            let _ = std::fs::remove_dir(&apps);
        }
        if !had("icons") {
            let icons = d.data.join("icons");
            for p in [
                icons.join("hicolor").join("128x128").join("apps"),
                icons.join("hicolor").join("128x128"),
                icons.join("hicolor"),
                icons,
            ] {
                let _ = std::fs::remove_dir(p);
            }
        }
        if !had("mimeapps")
            && std::fs::read_to_string(&ml)
                .is_ok_and(|t| matches!(t.trim(), "" | "[Default Applications]"))
            && std::fs::remove_file(&ml).is_ok()
        {
            gone.push(ml.display().to_string());
        }
        if std::fs::remove_file(&mp).is_ok() {
            gone.push(mp.display().to_string());
        }
        Ok(format!("removed: {}", gone.join(", ")))
    }

    pub fn state(_instance: Option<&str>) -> State {
        let exe = this_exe().display().to_string();
        let Ok(d) = dirs() else {
            return State {
                exe,
                ..State::default()
            };
        };
        let entry = std::fs::read_to_string(d.data.join("applications").join(DESKTOP_ID))
            .ok()
            .filter(|t| t.lines().any(|l| l.starts_with(MARK_KEY)));
        let registered_exe = entry.as_ref().and_then(|t| {
            t.lines()
                .find_map(|l| l.strip_prefix("TryExec="))
                .map(|p| p.replace("\\\\", "\\"))
        });
        let other_copy = registered_exe
            .as_ref()
            .is_some_and(|r| *r != exe && Path::new(r).is_file());
        let ours = integrated(&d).unwrap_or_else(|| DESKTOP_ID.to_owned());
        let list = std::fs::read_to_string(d.config.join("mimeapps.list")).unwrap_or_default();
        let mut rows = Vec::new();
        for (what, mime) in [
            (".bsor", MIME_TYPES[0]),
            (".bsorlist", MIME_TYPES[1]),
            (".bplist", MIME_TYPES[2]),
            ("links", MIME_TYPES[3]),
        ] {
            let default = if has("xdg-mime") {
                run("xdg-mime", &["query", "default", mime])
                    .ok()
                    .filter(|s| !s.is_empty())
            } else {
                mimeapps_default(&list, mime)
            };
            let here = default.as_deref() == Some(ours.as_str());
            let state = match &default {
                _ if here => "Opens here".to_owned(),
                Some(o) => format!("Opens with {o}"),
                None => "Not set up".to_owned(),
            };
            rows.push(Row { what, state, here });
        }
        State {
            managed: true,
            registered: entry.is_some() || manifest(&d).is_file(),
            registered_exe,
            other_copy,
            exe,
            rows,
            note: String::new(),
        }
    }

    /// xdg-mime default for the claimed types (with the user's click: the consent), .bplist when ticked.
    pub fn make_default(bplist: bool) -> Result<String, String> {
        let d = dirs()?;
        let id = integrated(&d).unwrap_or_else(|| DESKTOP_ID.to_owned());
        let mut mimes: Vec<&str> = vec![MIME_TYPES[0], MIME_TYPES[1], MIME_TYPES[3]];
        if bplist {
            mimes.push(MIME_TYPES[2]);
        }
        let how = set_defaults(&d, &id, &mimes)?;
        Ok(format!(
            "{id} is the default of {} ({how})",
            mimes.join(", ")
        ))
    }

    /// A moved AppImage: the registered entry's program gone, the entry points at this one.
    pub fn startup_check(instance: Option<&str>) -> Option<String> {
        let d = dirs().ok()?;
        let t = std::fs::read_to_string(d.data.join("applications").join(DESKTOP_ID)).ok()?;
        if !t.lines().any(|l| l.starts_with(MARK_KEY)) {
            return None;
        }
        let reg = t
            .lines()
            .find_map(|l| l.strip_prefix("TryExec="))?
            .replace("\\\\", "\\");
        let exe = this_exe().display().to_string();
        if reg == exe || Path::new(&reg).is_file() {
            return None;
        }
        let mut w = Vec::new();
        write(
            &d.data.join("applications").join(DESKTOP_ID),
            desktop_entry(&exe, instance, &crate::applog::version()).as_bytes(),
            &mut w,
        )
        .ok()?;
        if has("update-desktop-database") {
            let apps_dir = d.data.join("applications").display().to_string();
            let _ = run("update-desktop-database", &[apps_dir.as_str()]);
        }
        Some(format!(
            "Files and links now open this copy (the set-up one, {reg}, is gone)"
        ))
    }
}

// ---- macOS ----

#[cfg(target_os = "macos")]
pub use mac::{make_default, remove, set_up, startup_check, state};

/// macOS' types (the bundle's Info.plist: exported .bsor / .bsorlist, imported .bplist).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub const MAC_TYPES: [(&str, &str); 3] = [
    (".bsor", "com.beatleader.replay.bsor"),
    (".bsorlist", "com.beatleader.replay.bsorlist"),
    (".bplist", "com.beatleader.replay.bplist"),
];

#[cfg(target_os = "macos")]
mod mac {
    use super::{Row, State, MAC_TYPES, SCHEME};
    use objc2::rc::Retained;
    use objc2::runtime::NSObjectProtocol;
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSString, NSURL};
    use objc2_uniform_type_identifiers::UTType;

    /// This app's bundle (the executable's .app ancestor), else the executable.
    fn bundle() -> std::path::PathBuf {
        let exe = std::env::current_exe().unwrap_or_default();
        exe.ancestors()
            .find(|p| p.extension().is_some_and(|e| e == "app"))
            .map(|p| p.to_owned())
            .unwrap_or(exe)
    }

    fn path_of(u: Option<Retained<NSURL>>) -> Option<String> {
        u.and_then(|u| u.path()).map(|p| p.to_string())
    }

    pub fn state(_instance: Option<&str>) -> State {
        let me = bundle().display().to_string();
        let ws = NSWorkspace::sharedWorkspace();
        let mut rows = Vec::new();
        // URLForApplicationToOpenContentType: macOS 12+
        let by_type = ws.respondsToSelector(objc2::sel!(URLForApplicationToOpenContentType:));
        for (what, uti) in MAC_TYPES {
            let app = if by_type {
                UTType::typeWithIdentifier(&NSString::from_str(uti))
                    .and_then(|t| path_of(ws.URLForApplicationToOpenContentType(&t)))
            } else {
                None
            };
            rows.push(row(what, app, &me));
        }
        let link = NSURL::URLWithString(&NSString::from_str(&format!("{SCHEME}://open")))
            .and_then(|u| path_of(ws.URLForApplicationToOpenURL(&u)));
        rows.push(row("links", link, &me));
        let note = if by_type {
            String::new()
        } else {
            "macOS 11: Finder's Get Info on a .bsor, Open with, Change All.".into()
        };
        State {
            managed: false,
            registered: true,
            registered_exe: None,
            other_copy: false,
            exe: me,
            rows,
            note,
        }
    }

    fn row(what: &'static str, app: Option<String>, me: &str) -> Row {
        let here = app.as_deref() == Some(me);
        let state = match &app {
            _ if here => "Opens here".to_owned(),
            Some(a) => format!(
                "Opens with {}",
                std::path::Path::new(a)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| a.clone())
            ),
            None => "Not set up".to_owned(),
        };
        Row { what, state, here }
    }

    pub fn set_up(_instance: Option<&str>, _bplist: bool) -> Result<String, String> {
        Err("macOS registers the app by its bundle (Info.plist): nothing to set up".into())
    }

    pub fn remove() -> Result<String, String> {
        Err("macOS registers the app by its bundle: moving it to the Trash removes it".into())
    }

    pub fn startup_check(_instance: Option<&str>) -> Option<String> {
        None
    }

    /// NSWorkspace's defaults for .bsor / .bsorlist (and .bplist when asked) and the scheme (macOS 12+; the system may
    /// ask the user, asynchronously: only ever from the user's click).
    pub fn make_default(bplist: bool) -> Result<String, String> {
        let ws = NSWorkspace::sharedWorkspace();
        if !ws.respondsToSelector(
            objc2::sel!(setDefaultApplicationAtURL:toOpenContentType:completionHandler:),
        ) {
            return Err("macOS 11: use Finder's Get Info, Open with, Change All".into());
        }
        let app = NSURL::fileURLWithPath(&NSString::from_str(&bundle().display().to_string()));
        let done = block2::RcBlock::new(|e: *mut objc2_foundation::NSError| {
            // SAFETY: the completion's error, null on success
            let err = unsafe { e.as_ref() }.map(|e| e.localizedDescription().to_string());
            println!(
                "{}",
                serde_json::json!({"event": "assocDefault", "ok": err.is_none(), "error": err})
            );
        });
        let mut asked = Vec::new();
        for (what, uti) in MAC_TYPES.iter().filter(|(w, _)| bplist || *w != ".bplist") {
            if let Some(t) = UTType::typeWithIdentifier(&NSString::from_str(uti)) {
                ws.setDefaultApplicationAtURL_toOpenContentType_completionHandler(
                    &app,
                    &t,
                    Some(&*done),
                );
                asked.push(*what);
            }
        }
        ws.setDefaultApplicationAtURL_toOpenURLsWithScheme_completionHandler(
            &app,
            &NSString::from_str(SCHEME),
            Some(&*done),
        );
        asked.push("links");
        Ok(format!("asked LaunchServices for {}", asked.join(", ")))
    }
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn state(_instance: Option<&str>) -> State {
    State::default()
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn set_up(_instance: Option<&str>, _bplist: bool) -> Result<String, String> {
    Err("not on this system".into())
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn remove() -> Result<String, String> {
    Err("not on this system".into())
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn make_default(_bplist: bool) -> Result<String, String> {
    Err("not on this system".into())
}
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn startup_check(_instance: Option<&str>) -> Option<String> {
    None
}

/// Whether this system registers by the user's consent (Windows, Linux: the start page's card, Set up / Remove).
pub fn consent_system() -> bool {
    cfg!(any(windows, target_os = "linux"))
}

/// A quick look at whether Set up was done (the card's rule; no subprocess).
pub fn registered_quick() -> bool {
    #[cfg(target_os = "linux")]
    {
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
        return data.is_some_and(|d| d.join("applications").join(DESKTOP_ID).is_file());
    }
    #[cfg(not(target_os = "linux"))]
    {
        state(None).registered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_commands() {
        let (open, url, icon) =
            win_commands(r"C:\Apps\BeatLeader Replays\BeatLeader Replays.exe", None);
        assert_eq!(
            open,
            r#""C:\Apps\BeatLeader Replays\BeatLeader Replays.exe" --open "%1""#
        );
        assert_eq!(
            url,
            r#""C:\Apps\BeatLeader Replays\BeatLeader Replays.exe" --url "%1""#
        );
        assert_eq!(
            icon,
            r#""C:\Apps\BeatLeader Replays\BeatLeader Replays.exe",0"#
        );
        assert_eq!(
            win_commands("x.exe", Some("links1")).0,
            r#""x.exe" --instance-name links1 --open "%1""#
        );
        assert_eq!(
            win_commands("x.exe", Some("default")).1,
            r#""x.exe" --url "%1""#
        );
        let exts: Vec<&str> = WIN_TYPES
            .iter()
            .flat_map(|t| t.2.iter().chain(t.3.iter()).copied())
            .collect();
        assert_eq!(exts, [".bsor", ".bsortemp", ".bsorlist", ".bplist"]);
        assert!(
            WIN_TYPES.iter().all(|t| !t.2.contains(&".bplist")),
            ".bplist is never claimed as a default"
        );
    }

    #[test]
    fn desktop_entry_and_exec() {
        assert_eq!(
            exec_quote("/home/a b/Beat$Leader`x\".AppImage"),
            r#""/home/a b/Beat\\$Leader\\`x\\".AppImage""#
        );
        assert_eq!(exec_quote("/x/100%/a"), "/x/100%%/a");
        assert_eq!(exec_quote("/x/a b%"), "\"/x/a b%%\"");
        assert_eq!(exec_quote("/x\\y"), "\"/x\\\\\\\\y\"");
        let e = desktop_entry(
            "/home/u/Apps/BeatLeader-Replays.AppImage",
            Some("links1"),
            "0.1.0 dev",
        );
        assert!(e.contains("\nExec=/home/u/Apps/BeatLeader-Replays.AppImage --instance-name links1 --open %U\n"), "{e}");
        assert!(e.contains("\nTryExec=/home/u/Apps/BeatLeader-Replays.AppImage\n"));
        assert!(e.contains("\nMimeType=application/x-bsor;application/x-bsorlist;application/x-bplist;x-scheme-handler/beatleader-replays;\n"));
        assert!(e.contains(&format!("\n{MARK_KEY}=0.1.0 dev\n")));
        assert!(
            MIME_PACKAGE.contains("application/x-bsorlist")
                && MIME_PACKAGE.contains("0x442d3d69")
                && MIME_PACKAGE.contains("application/x-bplist")
        );
    }

    #[test]
    fn mimeapps_edits() {
        let text = "[Default Applications]\ntext/html=firefox.desktop;\napplication/x-bsor=com.beatleader.replay.desktop;\nx-scheme-handler/beatleader-replays=com.beatleader.replay.desktop;other.desktop;\n\n[Added Associations]\napplication/x-bsor=com.beatleader.replay.desktop;\n# a comment\n";
        let kept = mimeapps_without(text, DESKTOP_ID);
        assert_eq!(kept, "[Default Applications]\ntext/html=firefox.desktop;\nx-scheme-handler/beatleader-replays=other.desktop;\n\n[Added Associations]\n# a comment\n");
        assert_eq!(
            mimeapps_default(text, "application/x-bsor").as_deref(),
            Some(DESKTOP_ID)
        );
        assert_eq!(mimeapps_default(text, "application/x-bplist"), None);
        let added = mimeapps_with(
            "[Default Applications]\ntext/html=firefox.desktop;\n[Other]\nx=y\n",
            DESKTOP_ID,
            &["application/x-bsor", "text/html"],
        );
        assert_eq!(added, "[Default Applications]\ntext/html=com.beatleader.replay.desktop;\napplication/x-bsor=com.beatleader.replay.desktop;\n[Other]\nx=y\n");
        assert_eq!(
            mimeapps_with("", DESKTOP_ID, &["application/x-bsor"]),
            "[Default Applications]\napplication/x-bsor=com.beatleader.replay.desktop;\n"
        );
        assert_eq!(
            mimeapps_without(
                &mimeapps_with("", DESKTOP_ID, &["application/x-bsor"]),
                DESKTOP_ID
            ),
            "[Default Applications]\n"
        );
    }
}
