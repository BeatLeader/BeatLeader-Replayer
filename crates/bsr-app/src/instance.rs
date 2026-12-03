//! One running app per user: a later launch forwards its link or files to the running app and exits. The receiver
//! re-checks them as its own command line, so forwarding adds no trust.
//!   - Windows: a per-user named mutex decides who runs; the running app serves a message-mode named pipe (first
//!     instance, local clients, a DACL for this user alone).
//!   - Linux: the session bus name com.beatleader.replay[.<name>] with org.freedesktop.Application.
//!   - macOS: LaunchServices already keeps one instance per bundle (Apple events reach it); nothing here.
//! Automated runs only take part with `--instance-name <n>` (`default`: the real one).

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    /// Checked again by the receiver.
    Url(String),
    /// Absolute paths, opened together.
    Files(Vec<PathBuf>),
    Activate,
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
pub const MAX_MESSAGE: usize = 64 * 1024;

/// `{"v":1,"kind":"url"|"files"|"activate","url":..,"files":[..],"cwd":..}`
pub fn encode(r: &Request, cwd: Option<&Path>) -> String {
    let mut m = serde_json::json!({"v": 1});
    match r {
        Request::Url(u) => {
            m["kind"] = "url".into();
            m["url"] = u.as_str().into();
        }
        Request::Files(f) => {
            m["kind"] = "files".into();
            m["files"] = f
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .into();
        }
        Request::Activate => m["kind"] = "activate".into(),
    }
    if let Some(c) = cwd {
        m["cwd"] = c.display().to_string().into();
    }
    m.to_string()
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn decode(bytes: &[u8]) -> Result<Request, String> {
    if bytes.len() > MAX_MESSAGE {
        return Err(format!(
            "a message of {} bytes (over {MAX_MESSAGE})",
            bytes.len()
        ));
    }
    let v: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| format!("not JSON ({e})"))?;
    if v["v"].as_u64() != Some(1) {
        return Err("not version 1".into());
    }
    match v["kind"].as_str() {
        Some("url") => v["url"]
            .as_str()
            .filter(|u| !u.is_empty())
            .map(|u| Request::Url(u.to_owned()))
            .ok_or_else(|| "a url message without its url".into()),
        Some("files") => {
            let list = v["files"]
                .as_array()
                .ok_or("a files message without files")?;
            let mut files = Vec::new();
            for f in list {
                let p = PathBuf::from(f.as_str().ok_or("a file that is not a string")?);
                if !p.is_absolute() {
                    return Err(format!("{}: not an absolute path", p.display()));
                }
                files.push(p);
            }
            if files.is_empty() {
                return Err("no files".into());
            }
            Ok(Request::Files(files))
        }
        Some("activate") => Ok(Request::Activate),
        other => Err(format!("an unknown kind {other:?}")),
    }
}

/// An existing local file or folder, made absolute; file:// URIs too (Linux's %U).
pub fn local_path(arg: &str) -> Option<PathBuf> {
    let p = match arg.strip_prefix("file://") {
        Some(rest) => PathBuf::from(percent_decode(
            rest.strip_prefix("localhost").unwrap_or(rest),
        )),
        None => PathBuf::from(arg),
    };
    if !p.exists() {
        return None;
    }
    std::path::absolute(&p).ok()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The first 300 characters, for the log.
pub fn short(link: &str) -> String {
    let mut s: String = link.chars().take(300).collect();
    if s.len() < link.len() {
        s.push('…');
    }
    s
}

#[derive(Clone, Debug)]
pub struct Incoming {
    pub request: Request,
    pub from_pid: Option<u32>,
    pub via: &'static str,
}

static INCOMING: std::sync::Mutex<Vec<Incoming>> = std::sync::Mutex::new(Vec::new());

#[cfg_attr(target_os = "macos", allow(dead_code))]
fn push(i: Incoming) {
    if let Ok(mut q) = INCOMING.lock() {
        q.push(i);
    }
}

/// The requests forwarded since the last call.
pub fn take_incoming() -> Vec<Incoming> {
    INCOMING
        .lock()
        .map(|mut q| std::mem::take(&mut *q))
        .unwrap_or_default()
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
pub enum Claim {
    /// This launch serves the channel for the process' life.
    Primary,
    /// The requests went to the running app (its PID when known).
    Forwarded(Option<u32>),
    /// No single instance (the reason).
    Alone(String),
}

/// None for `default`, else a test instance's own name (letters, digits, '_', at most 32).
pub fn name_part(name: &str) -> Result<Option<String>, String> {
    if name == "default" {
        return Ok(None);
    }
    let ok = !name.is_empty()
        && name.len() <= 32
        && name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    ok.then(|| Some(name.to_owned())).ok_or_else(|| {
        format!("--instance-name {name}: letters, digits and _ (at most 32), or default")
    })
}

/// Takes the instance, or forwards `requests` to the running one when `forward`.
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn claim(name: Option<&str>, requests: &[Request], forward: bool) -> Claim {
    let part = match name.map(name_part).transpose() {
        Ok(p) => p.flatten(),
        Err(e) => return Claim::Alone(e),
    };
    let cwd = std::env::current_dir().ok();
    let messages: Vec<String> = if requests.is_empty() {
        vec![encode(&Request::Activate, cwd.as_deref())]
    } else {
        requests.iter().map(|r| encode(r, cwd.as_deref())).collect()
    };
    imp::claim(part.as_deref(), &messages, forward)
}

#[cfg(windows)]
mod imp {
    use super::{decode, push, Claim, Incoming, MAX_MESSAGE};
    use std::ffi::c_void;

    #[repr(C)]
    struct SecurityAttributes {
        length: u32,
        descriptor: *mut c_void,
        inherit: i32,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(attributes: *const c_void, owner: i32, name: *const u16) -> isize;
        fn GetLastError() -> u32;
        fn CloseHandle(h: isize) -> i32;
        fn CreateNamedPipeW(
            name: *const u16,
            open_mode: u32,
            pipe_mode: u32,
            instances: u32,
            out_size: u32,
            in_size: u32,
            timeout: u32,
            attributes: *const SecurityAttributes,
        ) -> isize;
        fn ConnectNamedPipe(pipe: isize, overlapped: *mut c_void) -> i32;
        fn DisconnectNamedPipe(pipe: isize) -> i32;
        fn ReadFile(
            file: isize,
            buffer: *mut u8,
            n: u32,
            read: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
        fn WriteFile(
            file: isize,
            buffer: *const u8,
            n: u32,
            written: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            attributes: *const c_void,
            disposition: u32,
            flags: u32,
            template: isize,
        ) -> isize;
        fn WaitNamedPipeW(name: *const u16, timeout: u32) -> i32;
        fn GetNamedPipeServerProcessId(pipe: isize, pid: *mut u32) -> i32;
        fn GetNamedPipeClientProcessId(pipe: isize, pid: *mut u32) -> i32;
        fn GetCurrentProcess() -> isize;
        // Same signature as platform.rs' declaration: one per symbol in the crate.
        fn LocalFree(mem: *mut u16) -> *mut u16;
    }
    #[link(name = "advapi32")]
    extern "system" {
        fn OpenProcessToken(process: isize, access: u32, token: *mut isize) -> i32;
        fn GetTokenInformation(
            token: isize,
            class: i32,
            info: *mut c_void,
            length: u32,
            returned: *mut u32,
        ) -> i32;
        fn ConvertSidToStringSidW(sid: *mut c_void, text: *mut *mut u16) -> i32;
        fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
            text: *const u16,
            revision: u32,
            descriptor: *mut *mut c_void,
            size: *mut u32,
        ) -> i32;
    }
    #[link(name = "user32")]
    extern "system" {
        fn AllowSetForegroundWindow(pid: u32) -> i32;
    }

    const ERROR_FILE_NOT_FOUND: u32 = 2;
    const ERROR_ALREADY_EXISTS: u32 = 183;
    const ERROR_PIPE_BUSY: u32 = 231;
    const ERROR_MORE_DATA: u32 = 234;
    const ERROR_PIPE_CONNECTED: u32 = 535;
    const INVALID: isize = -1;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// S-1-5-21-...
    fn user_sid() -> Result<String, String> {
        // SAFETY: the process token queried for TokenUser (1) into a buffer of the asked size; the SID's text freed with
        // LocalFree after copying
        unsafe {
            let mut token: isize = 0;
            if OpenProcessToken(GetCurrentProcess(), 0x0008, &mut token) == 0 {
                return Err(format!("OpenProcessToken: {}", GetLastError()));
            }
            let mut len = 0u32;
            GetTokenInformation(token, 1, std::ptr::null_mut(), 0, &mut len);
            let mut buf = vec![0u64; (len as usize).div_ceil(8).max(1)];
            let ok = GetTokenInformation(
                token,
                1,
                buf.as_mut_ptr().cast(),
                (buf.len() * 8) as u32,
                &mut len,
            );
            CloseHandle(token);
            if ok == 0 {
                return Err(format!("GetTokenInformation: {}", GetLastError()));
            }
            // TOKEN_USER starts with the SID pointer.
            let sid = *(buf.as_ptr() as *const *mut c_void);
            let mut text: *mut u16 = std::ptr::null_mut();
            if ConvertSidToStringSidW(sid, &mut text) == 0 {
                return Err(format!("ConvertSidToStringSidW: {}", GetLastError()));
            }
            let n = (0..).take_while(|&i| *text.add(i) != 0).count();
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(text, n));
            LocalFree(text);
            Ok(s)
        }
    }

    pub fn names(part: Option<&str>) -> Result<(String, String), String> {
        let sid = user_sid()?;
        let base = match part {
            Some(p) => format!("BeatLeaderReplays-{p}"),
            None => "BeatLeaderReplays".to_owned(),
        };
        Ok((
            format!("Local\\{base}-{sid}"),
            format!("\\\\.\\pipe\\{base}-{sid}"),
        ))
    }

    pub fn claim(part: Option<&str>, messages: &[String], forward: bool) -> Claim {
        let (mutex, pipe) = match names(part) {
            Ok(n) => n,
            Err(e) => return Claim::Alone(e),
        };
        let wm = wide(&mutex);
        // SAFETY: a named mutex owned from here; its handle kept for the process' life (the system releases it when the
        // process ends, a crash included)
        let (h, err) = unsafe {
            (
                CreateMutexW(std::ptr::null(), 1, wm.as_ptr()),
                GetLastError(),
            )
        };
        if h == 0 {
            return Claim::Alone(format!("CreateMutexW: {err}"));
        }
        if err != ERROR_ALREADY_EXISTS {
            return match serve(&pipe) {
                Ok(()) => Claim::Primary,
                Err(e) => Claim::Alone(e),
            };
        }
        // SAFETY: our handle of the other app's mutex, not needed
        unsafe { CloseHandle(h) };
        if !forward {
            return Claim::Alone("another app runs; this launch's form is not forwarded".into());
        }
        let mut pid = None;
        for m in messages {
            match send(&pipe, m.as_bytes()) {
                Ok(p) => pid = Some(p),
                Err(e) => return Claim::Alone(format!("forwarding failed: {e}")),
            }
        }
        Claim::Forwarded(pid)
    }

    /// Waits up to 5 s for a starting app; returns its PID and lets it take the foreground.
    fn send(pipe: &str, bytes: &[u8]) -> Result<u32, String> {
        let wp = wide(pipe);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        // SAFETY: the pipe opened for writing, one WriteFile (one message), closed; the PIDs read into locals
        unsafe {
            let h = loop {
                let h = CreateFileW(wp.as_ptr(), 0x4000_0000, 0, std::ptr::null(), 3, 0, 0);
                if h != INVALID {
                    break h;
                }
                let e = GetLastError();
                if std::time::Instant::now() >= deadline
                    || !(e == ERROR_FILE_NOT_FOUND || e == ERROR_PIPE_BUSY)
                {
                    return Err(format!("CreateFileW {pipe}: {e}"));
                }
                if e == ERROR_PIPE_BUSY {
                    WaitNamedPipeW(wp.as_ptr(), 1000);
                } else {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            };
            let mut pid = 0u32;
            GetNamedPipeServerProcessId(h, &mut pid);
            let mut written = 0u32;
            let ok = WriteFile(
                h,
                bytes.as_ptr(),
                bytes.len() as u32,
                &mut written,
                std::ptr::null_mut(),
            );
            let e = GetLastError();
            if pid != 0 {
                AllowSetForegroundWindow(pid);
            }
            CloseHandle(h);
            if ok == 0 || written as usize != bytes.len() {
                return Err(format!("WriteFile: {e}"));
            }
            Ok(pid)
        }
    }

    /// First pipe instance (no other process may hold the name), this user alone; each message decoded and queued.
    fn serve(pipe: &str) -> Result<(), String> {
        let sid = user_sid()?;
        let sddl = wide(&format!("D:P(A;;GA;;;{sid})"));
        let mut sd: *mut c_void = std::ptr::null_mut();
        // SAFETY: the descriptor made from the SDDL text; kept for the process' life (the pipe's attributes)
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                1,
                &mut sd,
                std::ptr::null_mut(),
            )
        } == 0
        {
            return Err(format!("the pipe's security descriptor: {}", unsafe {
                GetLastError()
            }));
        }
        let wp = wide(pipe);
        let sa = SecurityAttributes {
            length: std::mem::size_of::<SecurityAttributes>() as u32,
            descriptor: sd,
            inherit: 0,
        };
        // PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE; PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_WAIT |
        // PIPE_REJECT_REMOTE_CLIENTS; one instance
        // SAFETY: the name and the attributes live through the call
        let h = unsafe {
            CreateNamedPipeW(
                wp.as_ptr(),
                0x0000_0001 | 0x0008_0000,
                0x4 | 0x2 | 0x8,
                1,
                0,
                MAX_MESSAGE as u32 + 1,
                0,
                &sa,
            )
        };
        if h == INVALID {
            return Err(format!("CreateNamedPipeW {pipe}: {}", unsafe {
                GetLastError()
            }));
        }
        let h = h as usize;
        std::thread::Builder::new()
            .name("instance pipe".into())
            .spawn(move || {
                let h = h as isize;
                let mut buf = vec![0u8; MAX_MESSAGE + 1];
                loop {
                    // SAFETY: the pipe's handle (this thread's for the process' life), reads into the buffer's length
                    unsafe {
                        if ConnectNamedPipe(h, std::ptr::null_mut()) == 0 && GetLastError() != ERROR_PIPE_CONNECTED {
                            std::thread::sleep(std::time::Duration::from_millis(100));
                            continue;
                        }
                        let mut pid = 0u32;
                        GetNamedPipeClientProcessId(h, &mut pid);
                        let mut read = 0u32;
                        let ok = ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut read, std::ptr::null_mut());
                        let e = GetLastError();
                        DisconnectNamedPipe(h);
                        let r = if ok == 0 && e == ERROR_MORE_DATA { Err(format!("a message over {MAX_MESSAGE} bytes")) } else if ok == 0 { Err(format!("ReadFile: {e}")) } else { decode(&buf[..read as usize]) };
                        match r {
                            Ok(request) => push(Incoming { request, from_pid: (pid != 0).then_some(pid), via: "pipe" }),
                            Err(why) => println!("{}", serde_json::json!({"event": "forwardRefused", "via": "pipe", "fromPid": pid, "reason": why})),
                        }
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::{push, Claim, Incoming, Request};
    use std::collections::HashMap;
    use zbus::zvariant::OwnedValue;

    /// The desktop entry specification's D-Bus interface.
    struct Application;

    #[zbus::interface(name = "org.freedesktop.Application")]
    impl Application {
        async fn activate(
            &self,
            _platform_data: HashMap<String, OwnedValue>,
            #[zbus(header)] h: zbus::message::Header<'_>,
            #[zbus(connection)] c: &zbus::Connection,
        ) {
            let pid = sender_pid(c, &h).await;
            push(Incoming {
                request: Request::Activate,
                from_pid: pid,
                via: "dbus",
            });
        }

        async fn open(
            &self,
            uris: Vec<String>,
            _platform_data: HashMap<String, OwnedValue>,
            #[zbus(header)] h: zbus::message::Header<'_>,
            #[zbus(connection)] c: &zbus::Connection,
        ) {
            let pid = sender_pid(c, &h).await;
            let mut files = Vec::new();
            for u in uris {
                if bsr_shell::deeplink::is_link(&u) {
                    push(Incoming {
                        request: Request::Url(u),
                        from_pid: pid,
                        via: "dbus",
                    });
                } else if let Some(p) = super::local_path(&u) {
                    files.push(p);
                } else {
                    println!(
                        "{}",
                        serde_json::json!({"event": "forwardRefused", "via": "dbus", "fromPid": pid, "reason": "neither a file nor a link", "uri": super::short(&u)})
                    );
                }
            }
            if !files.is_empty() {
                push(Incoming {
                    request: Request::Files(files),
                    from_pid: pid,
                    via: "dbus",
                });
            }
        }

        async fn activate_action(
            &self,
            action: String,
            _parameter: Vec<OwnedValue>,
            _platform_data: HashMap<String, OwnedValue>,
            #[zbus(header)] h: zbus::message::Header<'_>,
            #[zbus(connection)] c: &zbus::Connection,
        ) {
            let pid = sender_pid(c, &h).await;
            println!(
                "{}",
                serde_json::json!({"event": "forwardRefused", "via": "dbus", "fromPid": pid, "reason": format!("no action {action}")})
            );
        }
    }

    async fn sender_pid(c: &zbus::Connection, h: &zbus::message::Header<'_>) -> Option<u32> {
        let sender = h.sender()?.to_owned();
        let proxy = zbus::fdo::DBusProxy::new(c).await.ok()?;
        proxy
            .get_connection_unix_process_id(sender.into())
            .await
            .ok()
    }

    pub fn names(part: Option<&str>) -> (String, String) {
        match part {
            Some(p) => (
                format!("com.beatleader.replay.{p}"),
                format!("/com/beatleader/replay/{p}"),
            ),
            None => (
                "com.beatleader.replay".to_owned(),
                "/com/beatleader/replay".to_owned(),
            ),
        }
    }

    /// Kept for the process' life: the name and the interface live with it.
    static CONNECTION: std::sync::OnceLock<zbus::blocking::Connection> = std::sync::OnceLock::new();

    pub fn claim(part: Option<&str>, messages: &[String], forward: bool) -> Claim {
        let (name, path) = names(part);
        let e = |e: zbus::Error| e.to_string();
        let conn = match zbus::blocking::connection::Builder::session()
            .and_then(|b| b.serve_at(path.as_str(), Application))
            .and_then(|b| b.build())
        {
            Ok(c) => c,
            Err(err) => return Claim::Alone(format!("no session bus ({})", e(err))),
        };
        match conn.request_name_with_flags(
            name.as_str(),
            zbus::fdo::RequestNameFlags::DoNotQueue.into(),
        ) {
            Ok(zbus::fdo::RequestNameReply::PrimaryOwner)
            | Ok(zbus::fdo::RequestNameReply::AlreadyOwner) => {
                let _ = CONNECTION.set(conn);
                return Claim::Primary;
            }
            // zbus reports RequestName's Exists as Error::NameTaken.
            Ok(_) | Err(zbus::Error::NameTaken) => {}
            Err(err) => return Claim::Alone(format!("RequestName {name}: {}", e(err))),
        }
        if !forward {
            return Claim::Alone("another app runs; this launch's form is not forwarded".into());
        }
        let pid = conn
            .call_method(
                Some("org.freedesktop.DBus"),
                "/org/freedesktop/DBus",
                Some("org.freedesktop.DBus"),
                "GetConnectionUnixProcessID",
                &(name.as_str(),),
            )
            .ok()
            .and_then(|m| m.body().deserialize::<u32>().ok());
        let mut platform: HashMap<&str, zbus::zvariant::Value<'_>> = HashMap::new();
        for (key, var) in [
            ("activation-token", "XDG_ACTIVATION_TOKEN"),
            ("desktop-startup-id", "DESKTOP_STARTUP_ID"),
        ] {
            if let Ok(v) = std::env::var(var) {
                platform.insert(key, zbus::zvariant::Value::from(v));
            }
        }
        for m in messages {
            let r = match super::decode(m.as_bytes()) {
                Ok(Request::Url(u)) => conn
                    .call_method(
                        Some(name.as_str()),
                        path.as_str(),
                        Some("org.freedesktop.Application"),
                        "Open",
                        &(vec![u], &platform),
                    )
                    .map(|_| ()),
                Ok(Request::Files(f)) => {
                    let uris: Vec<String> =
                        f.iter().map(|p| crate::platform::file_uri(p)).collect();
                    conn.call_method(
                        Some(name.as_str()),
                        path.as_str(),
                        Some("org.freedesktop.Application"),
                        "Open",
                        &(uris, &platform),
                    )
                    .map(|_| ())
                }
                Ok(Request::Activate) => conn
                    .call_method(
                        Some(name.as_str()),
                        path.as_str(),
                        Some("org.freedesktop.Application"),
                        "Activate",
                        &(&platform,),
                    )
                    .map(|_| ()),
                Err(err) => return Claim::Alone(err),
            };
            if let Err(err) = r {
                return Claim::Alone(format!("forwarding failed: {}", e(err)));
            }
        }
        Claim::Forwarded(pid)
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod imp {
    use super::Claim;

    #[allow(dead_code)]
    pub fn claim(_part: Option<&str>, _messages: &[String], _forward: bool) -> Claim {
        Claim::Alone(
            "LaunchServices keeps one app per bundle (the Apple events reach the running one)"
                .into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_round_trip() {
        let abs = std::env::temp_dir().join("x.bsor");
        for r in [
            Request::Url("beatleader-replays://open?scoreId=1".into()),
            Request::Files(vec![abs.clone()]),
            Request::Activate,
        ] {
            let m = encode(&r, Some(Path::new("/tmp")));
            assert!(m.starts_with("{\"") && m.len() < 400, "{m}");
            assert_eq!(decode(m.as_bytes()), Ok(r));
        }
    }

    #[test]
    fn bad_messages() {
        let cases: &[(&str, &str)] = &[
            ("{", "not JSON"),
            (r#"{"v":2,"kind":"activate"}"#, "not version 1"),
            (r#"{"v":1,"kind":"run","cmd":"calc"}"#, "an unknown kind"),
            (r#"{"v":1,"kind":"url"}"#, "a url message without its url"),
            (
                r#"{"v":1,"kind":"files","files":["relative.bsor"]}"#,
                "relative.bsor: not an absolute path",
            ),
            (r#"{"v":1,"kind":"files","files":[]}"#, "no files"),
            (
                r#"{"v":1,"kind":"files","files":[1]}"#,
                "a file that is not a string",
            ),
        ];
        for (m, want) in cases {
            let got = decode(m.as_bytes()).unwrap_err();
            assert!(got.starts_with(want), "{m}: {got}");
        }
        let big = format!(
            r#"{{"v":1,"kind":"url","url":"{}"}}"#,
            "a".repeat(MAX_MESSAGE)
        );
        assert!(decode(big.as_bytes()).unwrap_err().contains("over 65536"));
    }

    #[test]
    fn names_and_paths() {
        assert_eq!(name_part("default"), Ok(None));
        assert_eq!(name_part("links1"), Ok(Some("links1".into())));
        assert!(
            name_part("1x").is_err()
                && name_part("a/b").is_err()
                && name_part("").is_err()
                && name_part(&"a".repeat(33)).is_err()
        );
        assert_eq!(percent_decode("/home/a%20b/x%2Ebsor%"), "/home/a b/x.bsor%");
        assert_eq!(local_path("this-file-does-not-exist.bsor"), None);
        let here = std::env::current_dir().unwrap();
        assert_eq!(local_path("."), std::path::absolute(&here).ok());
        assert_eq!(short(&"x".repeat(400)).chars().count(), 301);
    }
}
