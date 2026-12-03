//! Linux's own calls behind platform.rs: CPU time (getrusage, /proc/self/task), the clipboard, the file and folder
//! dialogs through the XDG desktop portal's FileChooser (D-Bus), links through xdg-open, fontconfig's fc-match.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::FileDialog;

pub fn process_cpu_seconds() -> Option<f64> {
    // SAFETY: an out struct for the call
    let mut u: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: as above
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut u) } != 0 {
        return None;
    }
    let t = |v: libc::timeval| v.tv_sec as f64 + v.tv_usec as f64 / 1e6;
    Some(t(u.ru_utime) + t(u.ru_stime))
}

/// This process's threads: (comm, ms of user + system time) from /proc/self/task/<tid>/{comm,stat}.
pub fn threads() -> Vec<(String, f64)> {
    // SAFETY: a plain query
    let tick = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    let tick = if tick > 0 { tick as f64 } else { 100.0 };
    let mut out = Vec::new();
    let Ok(dir) = std::fs::read_dir("/proc/self/task") else {
        return out;
    };
    for e in dir.flatten() {
        let p = e.path();
        let name = std::fs::read_to_string(p.join("comm"))
            .map(|s| s.trim_end().to_owned())
            .unwrap_or_default();
        let Ok(stat) = std::fs::read_to_string(p.join("stat")) else {
            continue;
        };
        // the fields after the command's closing parenthesis: state is field 3, utime 14, stime 15
        let Some(rest) = stat.rfind(')').map(|i| &stat[i + 1..]) else {
            continue;
        };
        let f: Vec<&str> = rest.split_whitespace().collect();
        let ticks = |i: usize| f.get(i).and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
        out.push((name, (ticks(11) + ticks(12)) / tick * 1000.0));
    }
    out
}

/// A Wayland window uses its own connection's data device (the compositor offers the selection to the focused client's
/// wl_data_device on every compositor, GNOME's included); X11 windows and offscreen runs use X11's CLIPBOARD (arboard).
/// arboard alone under Wayland talks to XWayland, whose CLIPBOARD follows the Wayland selection only while an X11 window
/// has the focus.
enum Clip {
    Wayland(smithay_clipboard::Clipboard),
    X11(arboard::Clipboard),
}

thread_local! {
    /// arboard owns the X11 selection on its own thread while the instance lives; smithay's worker uses winit's display.
    static CLIP: std::cell::RefCell<Option<Clip>> = const { std::cell::RefCell::new(None) };
}

/// A Wayland window's own connection's clipboard; else X11's, made at the first use.
pub fn init_clipboard(window: &winit::window::Window) {
    use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
    let Ok(h) = window.display_handle() else {
        return;
    };
    if let RawDisplayHandle::Wayland(w) = h.as_raw() {
        // SAFETY: winit's wl_display, alive while the event loop lives; drop_clipboard ends the clipboard's worker
        // before main drops the event loop
        let c = unsafe { smithay_clipboard::Clipboard::new(w.display.as_ptr()) };
        CLIP.with(|cell| *cell.borrow_mut() = Some(Clip::Wayland(c)));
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

/// Ends the clipboard's worker, which uses winit's display: call before the display goes.
pub fn drop_clipboard() {
    let _ = CLIP.try_with(|cell| cell.borrow_mut().take());
}

fn with_clip<T>(f: impl FnOnce(&mut Clip) -> Option<T>) -> Option<T> {
    CLIP.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            match arboard::Clipboard::new() {
                Ok(cb) => *c = Some(Clip::X11(cb)),
                Err(e) => {
                    eprintln!("clipboard: {e}");
                    return None;
                }
            }
        }
        c.as_mut().and_then(f)
    })
}

pub fn clipboard_text() -> Option<String> {
    with_clip(|c| match c {
        Clip::Wayland(w) => w
            .load()
            .map_err(|e| eprintln!("clipboard (wayland): {e}"))
            .ok(),
        Clip::X11(x) => x.get_text().ok(),
    })
}

pub fn set_clipboard_text(text: &str) {
    let _ = with_clip(|c| match c {
        Clip::Wayland(w) => {
            w.store(text.to_owned());
            Some(())
        }
        Clip::X11(x) => x
            .set_text(text.to_owned())
            .map_err(|e| eprintln!("clipboard: {e}"))
            .ok(),
    });
}

/// X11 test input to the app's own window: "focus" (winit delivers keys only to its focused window), or a key press and
/// release sent with XSendEvent, which winit turns into ModifiersChanged and KeyboardInput like a real key's. Keys like
/// "ctrl+v", "Return" (X keysym names after the modifiers).
pub fn x11_proof_input(window: &winit::window::Window, spec: &str) -> Result<(), String> {
    use winit::raw_window_handle::{
        HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle,
    };
    use x11_dl::xlib;
    let RawDisplayHandle::Xlib(d) = window.display_handle().map_err(|e| e.to_string())?.as_raw()
    else {
        return Err("not an X11 window".into());
    };
    let RawWindowHandle::Xlib(w) = window.window_handle().map_err(|e| e.to_string())?.as_raw()
    else {
        return Err("not an X11 window".into());
    };
    let display = d
        .display
        .ok_or("no Xlib display")?
        .as_ptr()
        .cast::<xlib::Display>();
    let win = w.window;
    let x = xlib::Xlib::open().map_err(|e| e.to_string())?;
    // SAFETY: winit's own Xlib display and window, used on the main thread (the event loop's), as winit itself does
    unsafe {
        if spec == "focus" {
            (x.XSetInputFocus)(display, win, xlib::RevertToParent, xlib::CurrentTime);
            (x.XFlush)(display);
            return Ok(());
        }
        let mut state = 0;
        let mut name = spec;
        while let Some((m, rest)) = name.split_once('+') {
            state |= match m {
                "ctrl" => xlib::ControlMask,
                "shift" => xlib::ShiftMask,
                "alt" => xlib::Mod1Mask,
                _ => return Err(format!("modifier {m}?")),
            };
            name = rest;
        }
        let c = std::ffi::CString::new(name).map_err(|e| e.to_string())?;
        let sym = (x.XStringToKeysym)(c.as_ptr());
        let code = (x.XKeysymToKeycode)(display, sym);
        if code == 0 {
            return Err(format!("no keycode for {name}"));
        }
        let root = (x.XDefaultRootWindow)(display);
        for ty in [xlib::KeyPress, xlib::KeyRelease] {
            let key = xlib::XKeyEvent {
                type_: ty,
                serial: 0,
                send_event: xlib::True,
                display,
                window: win,
                root,
                subwindow: 0,
                time: xlib::CurrentTime,
                x: 10,
                y: 10,
                x_root: 10,
                y_root: 10,
                state,
                keycode: u32::from(code),
                same_screen: xlib::True,
            };
            let mut ev = xlib::XEvent { key };
            // mask 0: the event goes to the window's creator, this app
            (x.XSendEvent)(display, win, xlib::False, 0, &mut ev);
        }
        (x.XFlush)(display);
    }
    Ok(())
}

/// An https link in the user's browser through xdg-open (its process waited for on a thread).
pub fn open_url(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    match std::process::Command::new("xdg-open").arg(url).spawn() {
        Ok(mut child) => {
            let _ = std::thread::Builder::new()
                .name("xdg-open".into())
                .spawn(move || child.wait());
        }
        Err(e) => eprintln!("xdg-open: {e}"),
    }
}

/// The window the portal's dialogs belong to ("x11:<XID in hex>"; Wayland's needs xdg-foreign: none, the dialog is not
/// tied to the window there).
pub static PORTAL_PARENT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// At the window's creation.
pub fn set_portal_parent(window: &winit::window::Window) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let parent = match window.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Xlib(h)) => format!("x11:{:x}", h.window),
        Ok(RawWindowHandle::Xcb(h)) => format!("x11:{:x}", h.window.get()),
        _ => String::new(),
    };
    println!(
        "{}",
        serde_json::json!({"event": "portalParent", "parent": parent})
    );
    if let Ok(mut p) = PORTAL_PARENT.lock() {
        *p = parent;
    }
}

/// What a dialog asks the portal for; `filters`: (name, glob patterns).
#[derive(Clone, Debug, PartialEq)]
pub struct PortalSpec {
    pub save: bool,
    pub title: &'static str,
    pub filters: Vec<(&'static str, Vec<&'static str>)>,
    pub multiple: bool,
    pub directory: bool,
    pub name: Option<String>,
}

/// Windows' titles and filters; a map's folder is picked by its Info.dat as on Windows (the portal picks files or
/// folders, not both). `None`: the folder dialog.
pub fn portal_spec(kind: Option<FileDialog>, name: &str) -> PortalSpec {
    let open = |title: &'static str,
                filters: Vec<(&'static str, Vec<&'static str>)>,
                multiple: bool| PortalSpec {
        save: false,
        title,
        filters,
        multiple,
        directory: false,
        name: None,
    };
    let info = (
        "A map's folder (its Info.dat)",
        vec!["Info.dat", "info.dat"],
    );
    match kind {
        None => PortalSpec { save: false, title: "A map's folder, CustomLevels or CustomWIPLevels", filters: Vec::new(), multiple: false, directory: true, name: None },
        Some(FileDialog::ExportSettings) => PortalSpec { save: true, title: "Export settings", filters: vec![("Settings (*.json)", vec!["*.json"])], multiple: false, directory: false, name: Some("web-replays-settings.json".into()) },
        Some(FileDialog::ExportHsv) => PortalSpec { save: true, title: "Export the hit score config", filters: vec![("HitScoreVisualizer config (*.json)", vec!["*.json"])], multiple: false, directory: false, name: Some(if name.is_empty() { "HitScoreVisualizerConfig.json".into() } else { name.to_owned() }) },
        Some(FileDialog::ImportHsv) => open("Import a hit score config", vec![("HitScoreVisualizer configs (*.json, *.hsv, *.hsvconfig)", vec!["*.json", "*.hsv", "*.hsvconfig"])], false),
        Some(FileDialog::OpenPlaylist) => open("Open a playlist", vec![("Playlists (*.bplist, *.bsorlist, *.json)", vec!["*.bplist", "*.bsorlist", "*.json"])], false),
        Some(FileDialog::HitSound) => open("Choose a hit sound", vec![("Sounds (*.mp3, *.wav, *.ogg)", vec!["*.mp3", "*.wav", "*.ogg"])], false),
        Some(FileDialog::StartReplays) => open("Open a replay, a map or a playlist", vec![("Replays, map zips, playlists (*.bsor, *.bsortemp, *.zip, *.bplist, *.bsorlist)", vec!["*.bsor", "*.bsortemp", "*.zip", "*.bplist", "*.bsorlist"]), info], true),
        Some(FileDialog::StartMaps) => open("Open a map", vec![("Map zips (*.zip)", vec!["*.zip"]), info], true),
        Some(FileDialog::OpenReplays) => open("Open replay files (a .bsor and its map's .zip)", vec![("Replays and maps (*.bsor, *.bsortemp, *.zip)", vec!["*.bsor", "*.bsortemp", "*.zip"])], true),
        Some(FileDialog::ImportSettings) => open("Import settings", vec![("Settings (*.json)", vec!["*.json"])], false),
    }
}

/// A file:// URI's path (percent-decoded); None for other schemes.
pub fn uri_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    // a host part, if any: file://localhost/path
    let rest = if rest.starts_with('/') {
        rest
    } else {
        &rest[rest.find('/')?..]
    };
    let b = rest.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    let hex = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push(h << 4 | l);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    use std::os::unix::ffi::OsStringExt;
    Some(PathBuf::from(std::ffi::OsString::from_vec(out)))
}

/// A path as a file:// URI (the bytes outside the unreserved set and '/' percent-encoded).
pub fn file_uri(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut s = String::from("file://");
    for &c in path.as_os_str().as_bytes() {
        if c.is_ascii_alphanumeric() || b"-._~/".contains(&c) {
            s.push(c as char);
        } else {
            s.push_str(&format!("%{c:02X}"));
        }
    }
    s
}

const DEST: &str = "org.freedesktop.portal.Desktop";
const DESKTOP: &str = "/org/freedesktop/portal/desktop";

/// The options a spec sends (a{sv}).
fn options<'a>(
    spec: &'a PortalSpec,
    token: &'a str,
) -> HashMap<&'static str, zbus::zvariant::Value<'a>> {
    use zbus::zvariant::Value;
    let mut o: HashMap<&'static str, Value<'a>> = HashMap::new();
    o.insert("handle_token", Value::from(token));
    o.insert("modal", Value::from(true));
    if spec.multiple {
        o.insert("multiple", Value::from(true));
    }
    if spec.directory {
        o.insert("directory", Value::from(true));
    }
    if !spec.filters.is_empty() {
        let filters: Vec<(String, Vec<(u32, String)>)> = spec
            .filters
            .iter()
            .map(|(n, globs)| {
                (
                    (*n).to_owned(),
                    globs.iter().map(|g| (0u32, (*g).to_owned())).collect(),
                )
            })
            .collect();
        o.insert("current_filter", Value::from(filters[0].clone()));
        o.insert("filters", Value::from(filters));
    }
    if let Some(n) = &spec.name {
        o.insert("current_name", Value::from(n.as_str()));
    }
    o
}

/// What the portal is asked, as JSON for the log.
fn spec_json(method: &str, parent: &str, spec: &PortalSpec) -> serde_json::Value {
    serde_json::json!({"method": method, "parent": parent, "title": spec.title, "filters": spec.filters, "multiple": spec.multiple, "directory": spec.directory, "currentName": spec.name, "modal": true})
}

/// The chosen paths (none: cancelled, closed, or no portal); blocks the caller's thread. `proof`: --dialog-proof's
/// answer, logged and returned without a request, or `portal:<s>`: the real dialog, closed by the app after s seconds.
pub fn portal_dialog(
    kind: Option<FileDialog>,
    name: &str,
    proof: Option<Vec<PathBuf>>,
) -> Vec<PathBuf> {
    let spec = portal_spec(kind, name);
    let method = if spec.save { "SaveFile" } else { "OpenFile" };
    let parent = PORTAL_PARENT.lock().map(|p| p.clone()).unwrap_or_default();
    let dialog = kind.map_or_else(|| "MapsFolder".to_owned(), |k| format!("{k:?}"));
    let mut real_for = None;
    if let Some(answer) = proof {
        let secs = answer
            .first()
            .and_then(|p| p.to_str())
            .and_then(|s| s.strip_prefix("portal:"))
            .and_then(|s| s.parse::<f64>().ok());
        match secs {
            Some(s) => real_for = Some(s),
            None => {
                let uris: Vec<String> = answer.iter().map(|p| file_uri(p)).collect();
                let paths: Vec<PathBuf> = uris.iter().filter_map(|u| uri_path(u)).collect();
                println!(
                    "{}",
                    serde_json::json!({"event": "dialogProof", "dialog": dialog, "portal": spec_json(method, &parent, &spec), "shown": false, "uris": uris, "answer": paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>()})
                );
                return paths;
            }
        }
    }
    match portal_call(&spec, method, &parent, &dialog, real_for) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("file dialog ({dialog}): the desktop portal: {e}");
            println!(
                "{}",
                serde_json::json!({"event": "dialogPortal", "dialog": dialog, "error": e})
            );
            Vec::new()
        }
    }
}

fn portal_call(
    spec: &PortalSpec,
    method: &str,
    parent: &str,
    dialog: &str,
    close_after: Option<f64>,
) -> Result<Vec<PathBuf>, String> {
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::{OwnedObjectPath, OwnedValue};
    static SERIAL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let e = |e: zbus::Error| e.to_string();
    let conn = Connection::session().map_err(e)?;
    let token = format!(
        "bsr{}_{}",
        std::process::id(),
        SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
    );
    // the request's object path is known before the call (the sender's unique name, ':' dropped and '.' as '_', and
    // the token): its Response is subscribed to first, so it cannot come before the subscription
    let unique = conn
        .unique_name()
        .map(|u| u.as_str().trim_start_matches(':').replace('.', "_"))
        .ok_or("no unique name")?;
    let expected = format!("{DESKTOP}/request/{unique}/{token}");
    let request = Proxy::new(
        &conn,
        DEST,
        expected.as_str(),
        "org.freedesktop.portal.Request",
    )
    .map_err(e)?;
    let mut responses = request.receive_signal("Response").map_err(e)?;
    let chooser =
        Proxy::new(&conn, DEST, DESKTOP, "org.freedesktop.portal.FileChooser").map_err(e)?;
    let opts = options(spec, &token);
    let at = std::time::Instant::now();
    let handle: OwnedObjectPath = chooser
        .call(method, &(parent, spec.title, opts))
        .map_err(e)?;
    println!(
        "{}",
        serde_json::json!({"event": "dialogPortal", "dialog": dialog, "method": method, "handle": handle.as_str(), "expected": handle.as_str() == expected, "portal": spec_json(method, parent, spec), "shown": true})
    );
    if let Some(secs) = close_after {
        // the real dialog stays up for `secs`, then the app closes it itself
        std::thread::sleep(std::time::Duration::from_secs_f64(secs));
        let req = Proxy::new(
            &conn,
            DEST,
            handle.as_str(),
            "org.freedesktop.portal.Request",
        )
        .map_err(e)?;
        let closed: Result<(), zbus::Error> = req.call("Close", &());
        println!(
            "{}",
            serde_json::json!({"event": "dialogPortal", "dialog": dialog, "closed": closed.is_ok(), "error": closed.err().map(|x| x.to_string()), "afterMs": (at.elapsed().as_secs_f64() * 1000.0).round()})
        );
        return Ok(Vec::new());
    }
    // an older portal names another request path: wait on that one
    let mut other;
    let signals: &mut zbus::blocking::proxy::SignalIterator<'_> = if handle.as_str() == expected {
        &mut responses
    } else {
        let p = Proxy::new(
            &conn,
            DEST,
            handle.as_str(),
            "org.freedesktop.portal.Request",
        )
        .map_err(e)?;
        other = p.receive_signal("Response").map_err(e)?;
        &mut other
    };
    let msg = signals.next().ok_or("the portal's connection closed")?;
    let (code, results): (u32, HashMap<String, OwnedValue>) =
        msg.body().deserialize().map_err(e)?;
    let uris: Vec<String> = results
        .get("uris")
        .and_then(|v| v.try_clone().ok())
        .and_then(|v| Vec::<String>::try_from(v).ok())
        .unwrap_or_default();
    println!(
        "{}",
        serde_json::json!({"event": "dialogPortal", "dialog": dialog, "response": code, "uris": uris, "ms": (at.elapsed().as_secs_f64() * 1000.0).round()})
    );
    Ok(if code == 0 {
        uris.iter().filter_map(|u| uri_path(u)).collect()
    } else {
        Vec::new()
    })
}

/// fontconfig's best match for `pattern` (fc-match): the file, the face index (the low 16 bits; a variable font's
/// named instance in the high ones), the family, the languages it covers.
pub fn font_match(pattern: &str) -> Option<(PathBuf, u32, String, String)> {
    let out = std::process::Command::new("fc-match")
        .arg("-f")
        .arg("%{file}\\n%{index}\\n%{family[0]}\\n%{lang}\\n")
        .arg(pattern)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut l = text.split('\n');
    let file = PathBuf::from(l.next()?.trim());
    let index = l.next()?.trim().parse::<u32>().ok()?;
    let family = l.next().unwrap_or("").trim().to_owned();
    let langs = l.next().unwrap_or("").trim().to_owned();
    file.is_file().then_some((file, index, family, langs))
}

/// The first of these files that exists (no fontconfig: the usual places of DejaVu / Noto / Liberation on Debian,
/// Fedora, Arch and openSUSE).
pub fn first_file(names: &[&str]) -> Option<PathBuf> {
    names.iter().map(PathBuf::from).find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_specs_as_the_dialogs() {
        use FileDialog as F;
        for k in [
            F::OpenReplays,
            F::ImportSettings,
            F::ExportSettings,
            F::ImportHsv,
            F::ExportHsv,
            F::OpenPlaylist,
            F::HitSound,
            F::StartReplays,
            F::StartMaps,
        ] {
            let s = portal_spec(Some(k), "");
            assert!(
                !s.title.is_empty() && !s.filters.is_empty() && !s.directory,
                "{k:?}"
            );
            assert_eq!(
                s.save,
                matches!(k, F::ExportSettings | F::ExportHsv),
                "{k:?}"
            );
            assert_eq!(s.name.is_some(), s.save, "{k:?}");
        }
        let start = portal_spec(Some(F::StartReplays), "");
        assert!(start.multiple && start.filters[1].1.contains(&"Info.dat"));
        assert!(portal_spec(None, "").directory);
        assert_eq!(
            portal_spec(Some(F::ExportHsv), "Mine.json").name.as_deref(),
            Some("Mine.json")
        );
    }

    #[test]
    fn file_uris_both_ways() {
        let p = Path::new("/home/a b/Beat Saber_Data/CustomLevels/1a2 (Song – x)/Info.dat");
        let u = file_uri(p);
        assert!(u.starts_with("file:///home/a%20b/"));
        assert_eq!(uri_path(&u).as_deref(), Some(p));
        assert_eq!(
            uri_path("file://localhost/tmp/x%2Fy").as_deref(),
            Some(Path::new("/tmp/x/y"))
        );
        assert_eq!(uri_path("https://x/y"), None);
        assert_eq!(
            uri_path("file:///tmp/100%").as_deref(),
            Some(Path::new("/tmp/100%"))
        );
    }
}
