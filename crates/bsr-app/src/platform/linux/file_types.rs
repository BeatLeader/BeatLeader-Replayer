use std::path::{Path, PathBuf};

use super::launchable_exe;
use crate::platform::associations::{Row, State};
use crate::platform::registration::desktop_entry::{
    desktop_entry, mimeapps_default, mimeapps_with, mimeapps_without, DESKTOP_ID, MARK_KEY,
    MIME_PACKAGE, MIME_TYPES,
};

pub(crate) use crate::platform::fallbacks::{MAKE_DEFAULT_LABEL, MAKE_DEFAULT_TIP};

pub(crate) const REGISTRATION_NEEDS_CONSENT: bool = true;
/// The mod managers hold .bplist: its default is offered, off unless ticked.
pub(crate) const OFFERS_BPLIST_DEFAULT: bool = true;

const ICON: &[u8] = include_bytes!("../../../../../web/assets/img/favicon-128.png");

fn xdg_base(var: &str, under_home: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(under_home)))
}

struct Dirs {
    data: PathBuf,
    config: PathBuf,
}

fn dirs() -> Result<Dirs, String> {
    Ok(Dirs {
        data: xdg_base("XDG_DATA_HOME", ".local/share").ok_or("no HOME")?,
        config: xdg_base("XDG_CONFIG_HOME", ".config").ok_or("no HOME")?,
    })
}

fn manifest(d: &Dirs) -> PathBuf {
    d.config
        .join("beatleader-replays")
        .join("assoc-manifest.json")
}

fn on_path(tool: &str) -> bool {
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

/// An AppImage integration tool's copy of this app's entry (StartupWMClass=com.beatleader.replay).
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
    if on_path("xdg-mime") {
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

pub(crate) fn set_up(instance: Option<&str>, bplist_default: bool) -> Result<String, String> {
    let d = dirs()?;
    let exe = launchable_exe().display().to_string();
    // Remove takes away only the folders Set up made; a second Set up keeps the first answer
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
        ICON,
        &mut written,
    )?;
    let mut tools = Vec::new();
    let (mime_dir, apps_dir) = (
        d.data.join("mime").display().to_string(),
        d.data.join("applications").display().to_string(),
    );
    if on_path("update-mime-database") {
        run("update-mime-database", &[mime_dir.as_str()])?;
        tools.push("update-mime-database");
    }
    if on_path("update-desktop-database") && other.is_none() {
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

pub(crate) fn remove() -> Result<String, String> {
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
        // another program's desktop entry stays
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
    if on_path("update-mime-database") && d.data.join("mime").is_dir() {
        let _ = run("update-mime-database", &[mime_dir.as_str()]);
    }
    if on_path("update-desktop-database") && d.data.join("applications").is_dir() {
        let _ = run("update-desktop-database", &[apps_dir.as_str()]);
    }
    // the folders Set up made, once only the databases' own files are left in them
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
    let desktop_left = std::fs::read_dir(&apps).is_ok_and(|r| {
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

pub(crate) fn state(_instance: Option<&str>) -> State {
    let exe = launchable_exe().display().to_string();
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
        let default = if on_path("xdg-mime") {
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

pub(crate) fn make_default(bplist: bool) -> Result<String, String> {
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

/// A moved AppImage: the entry points at this copy once the registered one is gone.
pub(crate) fn startup_check(instance: Option<&str>) -> Option<String> {
    let d = dirs().ok()?;
    let t = std::fs::read_to_string(d.data.join("applications").join(DESKTOP_ID)).ok()?;
    if !t.lines().any(|l| l.starts_with(MARK_KEY)) {
        return None;
    }
    let reg = t
        .lines()
        .find_map(|l| l.strip_prefix("TryExec="))?
        .replace("\\\\", "\\");
    let exe = launchable_exe().display().to_string();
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
    if on_path("update-desktop-database") {
        let apps_dir = d.data.join("applications").display().to_string();
        let _ = run("update-desktop-database", &[apps_dir.as_str()]);
    }
    Some(format!(
        "Files and links now open this copy (the set-up one, {reg}, is gone)"
    ))
}

/// Whether Set up was done, without a subprocess.
pub(crate) fn registered_quick() -> bool {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")));
    data.is_some_and(|d| d.join("applications").join(DESKTOP_ID).is_file())
}
