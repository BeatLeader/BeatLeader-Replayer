use crate::integration::deeplink::SCHEME;
use objc2::rc::Retained;
use objc2::runtime::NSObjectProtocol;
use objc2_app_kit::NSWorkspace;
use objc2_foundation::{NSString, NSURL};
use objc2_uniform_type_identifiers::UTType;

use super::bundle;
use crate::platform::associations::{Row, State};

/// The bundle registers them by its Info.plist (.bsor and .bsorlist exported, .bplist imported).
const FILE_TYPES: [(&str, &str); 3] = [
    (".bsor", "com.beatleader.replay.bsor"),
    (".bsorlist", "com.beatleader.replay.bsorlist"),
    (".bplist", "com.beatleader.replay.bplist"),
];

pub(crate) use crate::platform::fallbacks::{MAKE_DEFAULT_LABEL, MAKE_DEFAULT_TIP};

pub(crate) const REGISTRATION_NEEDS_CONSENT: bool = false;
pub(crate) const OFFERS_BPLIST_DEFAULT: bool = false;

fn path_of(u: Option<Retained<NSURL>>) -> Option<String> {
    u.and_then(|u| u.path()).map(|p| p.to_string())
}

pub(crate) fn state(_instance: Option<&str>) -> State {
    let me = bundle().display().to_string();
    let ws = NSWorkspace::sharedWorkspace();
    let mut rows = Vec::new();
    let macos_12 = ws.respondsToSelector(objc2::sel!(URLForApplicationToOpenContentType:));
    for (what, uti) in FILE_TYPES {
        let app = if macos_12 {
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
    let note = if macos_12 {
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

pub(crate) fn set_up(_instance: Option<&str>, _bplist: bool) -> Result<String, String> {
    Err("macOS registers the app by its bundle (Info.plist): nothing to set up".into())
}

pub(crate) fn remove() -> Result<String, String> {
    Err("macOS registers the app by its bundle: moving it to the Trash removes it".into())
}

pub(crate) fn startup_check(_instance: Option<&str>) -> Option<String> {
    None
}

/// The system may ask the user, asynchronously: only ever from the user's click.
pub(crate) fn make_default(bplist: bool) -> Result<String, String> {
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
    for (what, uti) in FILE_TYPES.iter().filter(|(w, _)| bplist || *w != ".bplist") {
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

pub(crate) fn registered_quick() -> bool {
    state(None).registered
}
