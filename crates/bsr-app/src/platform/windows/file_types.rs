use std::path::Path;

use crate::integration::deeplink::SCHEME;
use windows::core::HSTRING;
use windows::Win32::UI::Shell::{
    AssocQueryStringW, SHChangeNotify, ASSOCF_INIT_IGNOREUNKNOWN, ASSOCSTR, ASSOCSTR_EXECUTABLE,
    ASSOCSTR_FRIENDLYAPPNAME, SHCNE_ASSOCCHANGED, SHCNF_IDLIST,
};

use super::registry::{
    delete_user_key, delete_user_tree, Key, HKEY_LOCAL_MACHINE, READ, READ_WRITE,
};
use crate::platform::associations::{Row, State};
use crate::platform::registration::instance_switch;
use crate::platform::registration::progids::{
    commands, APP_NAME, CAPABILITIES, FILE_TYPES, MARK, URL_PROGID,
};

pub(crate) const REGISTRATION_NEEDS_CONSENT: bool = true;
pub(crate) const MAKE_DEFAULT_LABEL: &str = "Default apps…";
pub(crate) const MAKE_DEFAULT_TIP: &str = "Open Windows' Default apps for this app.";
pub(crate) const OFFERS_BPLIST_DEFAULT: bool = false;

const CLASSES: &str = "Software\\Classes";
const FIRST_WINDOWS_11_BUILD: u32 = 22000;

fn this_exe() -> String {
    std::env::current_exe()
        .unwrap_or_default()
        .display()
        .to_string()
}

fn marked(path: &str) -> Option<String> {
    Key::open_user(path, READ)?.get(MARK)
}

/// A key of ours: made (or remade) with the marker, its values set.
fn ours(path: &str, exe: &str, values: &[(&str, &str)]) -> Result<Key, String> {
    let (key, _) = Key::create_user(path)?;
    key.set(MARK, exe)?;
    for (name, value) in values {
        key.set(name, value)?;
    }
    Ok(key)
}

fn notify_associations_changed() {
    // SAFETY: no items with the notification
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

fn exe_file_name(exe: &str) -> String {
    Path::new(exe)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "bsr-app.exe".into())
}

pub(crate) fn set_up(instance: Option<&str>, _bplist_default: bool) -> Result<String, String> {
    let exe = this_exe();
    let commands = commands(&exe, instance);
    let mut done = Vec::new();
    for file_type in &FILE_TYPES {
        let base = format!("{CLASSES}\\{}", file_type.progid);
        ours(
            &base,
            &exe,
            &[("", file_type.name), ("FriendlyTypeName", file_type.name)],
        )?;
        ours(
            &format!("{base}\\DefaultIcon"),
            &exe,
            &[("", &commands.icon)],
        )?;
        ours(
            &format!("{base}\\shell\\open\\command"),
            &exe,
            &[("", &commands.open_files)],
        )?;
        done.push(file_type.progid);
    }
    let url_base = format!("{CLASSES}\\{URL_PROGID}");
    let url_key = ours(
        &url_base,
        &exe,
        &[
            ("", "Beat Saber Replayer link"),
            ("FriendlyTypeName", "Beat Saber Replayer link"),
        ],
    )?;
    url_key.set("URL Protocol", "")?;
    ours(
        &format!("{url_base}\\DefaultIcon"),
        &exe,
        &[("", &commands.icon)],
    )?;
    ours(
        &format!("{url_base}\\shell\\open\\command"),
        &exe,
        &[("", &commands.open_link)],
    )?;
    for file_type in &FILE_TYPES {
        for extension in file_type.extensions() {
            let path = format!("{CLASSES}\\{extension}");
            let (key, made) = Key::create_user(&path)?;
            if made {
                key.set(MARK, &exe)?;
            }
            if file_type.default_for.contains(&extension) {
                let current = key.get("").unwrap_or_default();
                if current.is_empty() || current.starts_with("BeatLeaderReplays.") {
                    key.set("", file_type.progid)?;
                }
                if made && extension == ".bsor" {
                    key.set("Content Type", "application/x-bsor")?;
                }
            }
            let (open_with, _) = Key::create_user(&format!("{path}\\OpenWithProgids"))?;
            open_with.set_none(file_type.progid)?;
        }
    }
    let scheme_path = format!("{CLASSES}\\{SCHEME}");
    let other_program = Key::open_user(&scheme_path, READ)
        .filter(|key| key.get(MARK).is_none())
        .and_then(|key| {
            key.open_child("shell\\open\\command", READ)
                .and_then(|command| command.get(""))
        });
    if let Some(command) = &other_program {
        done.push("(the scheme is another program's)");
        eprintln!("assoc: {SCHEME}: held by another program: {command}");
    } else {
        let scheme_key = ours(&scheme_path, &exe, &[("", "URL:Beat Saber Replayer link")])?;
        scheme_key.set("URL Protocol", "")?;
        ours(
            &format!("{scheme_path}\\DefaultIcon"),
            &exe,
            &[("", &commands.icon)],
        )?;
        ours(
            &format!("{scheme_path}\\shell\\open\\command"),
            &exe,
            &[("", &commands.open_link)],
        )?;
    }
    let application = format!("{CLASSES}\\Applications\\{}", exe_file_name(&exe));
    ours(&application, &exe, &[("FriendlyAppName", APP_NAME)])?;
    let (supported, _) = Key::create_user(&format!("{application}\\SupportedTypes"))?;
    for file_type in &FILE_TYPES {
        for extension in file_type.extensions() {
            supported.set(extension, "")?;
        }
    }
    ours(
        &format!("{application}\\shell\\open\\command"),
        &exe,
        &[("", &commands.open_files)],
    )?;
    for parent in ["Software\\BeatLeader", "Software\\BeatLeader\\Replays"] {
        let (key, made) = Key::create_user(parent)?;
        if made {
            key.set(MARK, &exe)?;
        }
    }
    ours(
        CAPABILITIES,
        &exe,
        &[
            ("ApplicationName", APP_NAME),
            (
                "ApplicationDescription",
                "Watch BeatLeader replays and preview Beat Saber maps",
            ),
            ("ApplicationIcon", &commands.icon),
        ],
    )?;
    let (file_associations, _) = Key::create_user(&format!("{CAPABILITIES}\\FileAssociations"))?;
    for file_type in &FILE_TYPES {
        for extension in file_type.extensions() {
            file_associations.set(extension, file_type.progid)?;
        }
    }
    let (url_associations, _) = Key::create_user(&format!("{CAPABILITIES}\\UrlAssociations"))?;
    url_associations.set(SCHEME, URL_PROGID)?;
    let (registered, _) = Key::create_user("Software\\RegisteredApplications")?;
    registered.set(APP_NAME, CAPABILITIES)?;
    notify_associations_changed();
    Ok(format!(
        "set up for {exe} ({}): {}",
        instance_switch(instance).trim(),
        done.join(", ")
    ))
}

pub(crate) fn remove() -> Result<String, String> {
    let mut gone = Vec::new();
    for file_type in &FILE_TYPES {
        for extension in file_type.extensions() {
            let path = format!("{CLASSES}\\{extension}");
            if marked(&path).is_some() {
                if delete_user_tree(&path) {
                    gone.push(extension.to_string());
                }
                continue;
            }
            let Some(key) = Key::open_user(&path, READ_WRITE) else {
                continue;
            };
            if key.get("").as_deref() == Some(file_type.progid) {
                key.delete_value("");
            }
            if let Some(open_with) = key.open_child("OpenWithProgids", READ_WRITE) {
                if open_with.delete_value(file_type.progid) {
                    gone.push(format!(
                        "{extension}\\OpenWithProgids\\{}",
                        file_type.progid
                    ));
                }
                if open_with.counts() == (0, 0) {
                    drop(open_with);
                    delete_user_key(&format!("{path}\\OpenWithProgids"));
                }
            }
        }
    }
    let mut keys: Vec<String> = FILE_TYPES
        .iter()
        .map(|t| format!("{CLASSES}\\{}", t.progid))
        .collect();
    keys.push(format!("{CLASSES}\\{URL_PROGID}"));
    keys.push(format!("{CLASSES}\\{SCHEME}"));
    let applications = format!("{CLASSES}\\Applications");
    if let Some(key) = Key::open_user(&applications, READ) {
        keys.extend(
            key.subkey_names()
                .into_iter()
                .map(|name| format!("{applications}\\{name}")),
        );
    }
    keys.push(CAPABILITIES.to_owned());
    for key in keys {
        if marked(&key).is_some() && delete_user_tree(&key) {
            gone.push(key);
        }
    }
    for parent in ["Software\\BeatLeader\\Replays", "Software\\BeatLeader"] {
        let only_the_mark = Key::open_user(parent, READ).is_some_and(|key| key.counts() == (0, 1));
        if marked(parent).is_some() && only_the_mark && delete_user_key(parent) {
            gone.push(parent.to_owned());
        }
    }
    if let Some(registered) = Key::open_user("Software\\RegisteredApplications", READ_WRITE) {
        if registered.get(APP_NAME).as_deref() == Some(CAPABILITIES)
            && registered.delete_value(APP_NAME)
        {
            gone.push(format!("RegisteredApplications\\{APP_NAME}"));
        }
    }
    notify_associations_changed();
    Ok(format!("removed: {}", gone.join(", ")))
}

/// The program a type or scheme opens with, UserChoice included; a type nothing holds gives None (not OpenWith.exe).
fn associated(what: &str, string: ASSOCSTR) -> Option<String> {
    let mut buffer = vec![0u16; 1024];
    let mut len = buffer.len() as u32;
    // SAFETY: the buffer's length in characters passed; the text NUL-terminated by the call
    let result = unsafe {
        AssocQueryStringW(
            ASSOCF_INIT_IGNOREUNKNOWN,
            string,
            &HSTRING::from(what),
            windows::core::PCWSTR::null(),
            Some(windows::core::PWSTR(buffer.as_mut_ptr())),
            &mut len,
        )
    };
    if result.0 != 0 {
        return None;
    }
    let chars = (len as usize).saturating_sub(1).min(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..chars])).filter(|s| !s.is_empty())
}

pub(crate) fn state(_instance: Option<&str>) -> State {
    let exe = this_exe();
    let registered_exe = marked(&format!("{CLASSES}\\{}", FILE_TYPES[0].progid));
    let other_copy = registered_exe
        .as_ref()
        .is_some_and(|r| !r.eq_ignore_ascii_case(&exe) && Path::new(r).is_file());
    let mut rows = Vec::new();
    for what in [".bsor", ".bsortemp", ".bsorlist", ".bplist", SCHEME] {
        let program = associated(what, ASSOCSTR_EXECUTABLE);
        let here = program
            .as_ref()
            .is_some_and(|p| p.eq_ignore_ascii_case(&exe));
        let state = match (&program, here) {
            (_, true) => "Opens here".to_owned(),
            (Some(_), false) => format!(
                "Opens with {}",
                associated(what, ASSOCSTR_FRIENDLYAPPNAME)
                    .or(program.clone())
                    .unwrap_or_default()
            ),
            (None, _) => "Not set up".to_owned(),
        };
        rows.push(Row {
            what: if what == SCHEME { "links" } else { what },
            state,
            here,
        });
    }
    let note = if windows_build() >= FIRST_WINDOWS_11_BUILD {
        String::new()
    } else {
        "Windows 10: in Settings, Choose defaults by file type, then .bsor: Beat Saber Replayer (or in Explorer: a .bsor's Open with, Choose another app, Beat Saber Replayer, Always).".into()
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

pub(crate) fn registered_quick() -> bool {
    state(None).registered
}

fn windows_build() -> u32 {
    Key::open(
        HKEY_LOCAL_MACHINE,
        "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
        READ,
    )
    .and_then(|key| key.get("CurrentBuildNumber"))
    .and_then(|build| build.parse().ok())
    .unwrap_or(0)
}

/// The choice stays the user's: UserChoice is hash-protected, so Settings opens at the app's Default apps page.
pub(crate) fn make_default(_bplist: bool) -> Result<String, String> {
    let uri = if windows_build() >= FIRST_WINDOWS_11_BUILD {
        "ms-settings:defaultapps?registeredAppUser=Beat%20Saber%20Replayer"
    } else {
        "ms-settings:defaultapps"
    };
    if super::shell::open_settings(uri) {
        Ok(format!("opened {uri}"))
    } else {
        Err(format!("{uri} did not open"))
    }
}

/// A registration whose program is gone (the zip extracted elsewhere) moves to this copy.
pub(crate) fn startup_check(instance: Option<&str>) -> Option<String> {
    let registered = marked(&format!("{CLASSES}\\{}", FILE_TYPES[0].progid))?;
    let exe = this_exe();
    if registered.eq_ignore_ascii_case(&exe) || Path::new(&registered).is_file() {
        return None;
    }
    set_up(instance, false).ok().map(|_| {
        format!("Files and links now open this copy (the set-up one, {registered}, is gone)")
    })
}
