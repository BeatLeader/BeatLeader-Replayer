//! The playlist header's badges and info form, the edits' answers and the playlist's load errors: every expectation
//! from node running web/playlist.js's own code (its render functions on a minimal DOM, its requests answered by a
//! stub).

use bsr_shell_core::json::{self, Json};
use bsr_shell_library::playlist::edit::{
    error_text, info_change, is_next_revision, save_error, visibility_badge, Role, VisibilityIcon,
};
use bsr_shell_library::playlist::scores_failed_message;

type Pair = (&'static str, &'static str);
type Header = (
    bool,
    bool,
    &'static str,
    &'static str,
    &'static str,
    bool,
    bool,
    &'static str,
    bool,
    bool,
);
type InfoSubmit = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<Pair>,
);
type Mutate = (Option<f64>, u16, &'static str, bool, Option<&'static str>);

#[test]
fn header_badges_as_the_page() {
    for (local, public, role, icon, label, public_class, enabled, title, role_badge, can_edit) in
        HEADERS
    {
        let role = Role::from_name(role);
        let badge = visibility_badge(*local, *public, role);
        let icon_name = match badge.icon {
            VisibilityIcon::FolderOpen => "folder-open",
            VisibilityIcon::Globe => "globe",
            VisibilityIcon::Lock => "lock",
        };
        let case = format!("{local} {public} {role:?}");
        assert_eq!(icon_name, *icon, "{case}");
        assert_eq!(badge.label, *label, "{case}");
        assert_eq!(badge.public, *public_class, "{case}");
        assert_eq!(badge.enabled, *enabled, "{case}");
        assert_eq!(badge.title, *title, "{case}");
        assert_eq!(role == Role::Editor, *role_badge, "{case}");
        assert_eq!(role.can_edit(), *can_edit, "{case}");
    }
}

#[test]
fn info_form_as_the_page() {
    for (title_input, description_input, title, description, want) in INFO_SUBMITS {
        let got = info_change(title_input, description_input, title, description);
        assert_eq!(
            got,
            want.map(|(t, d)| (t.to_owned(), d.to_owned())),
            "{title_input:?} {description_input:?}"
        );
    }
}

#[test]
fn errors_as_the_page() {
    for (status, body, want) in ERROR_TEXTS {
        assert_eq!(error_text(*status, body, "F"), *want, "{status:?} {body}");
    }
    for (revision, status, body, kept, flash) in MUTATES {
        let answer = json::parse(body).unwrap_or(Json::Null);
        let ok = (200..300).contains(status);
        assert_eq!(
            ok && is_next_revision(*revision, &answer),
            *kept,
            "{revision:?} {body}"
        );
        let got = (!ok).then(|| save_error(Some(*status), body));
        assert_eq!(got.as_deref(), *flash, "{status} {body}");
    }
    for (pick, status, want) in GO_FAILURES {
        assert_eq!(
            scores_failed_message(*status, pick),
            *want,
            "{pick} {status:?}"
        );
    }
}

// What web/playlist.js computed in node.
// (local, public, role, icon, label, public class, enabled, title, role badge, can edit)
const HEADERS: &[Header] = &[
    (
        false,
        false,
        "owner",
        "lock",
        "Private",
        false,
        true,
        "Make public",
        false,
        true,
    ),
    (
        false, false, "editor", "lock", "Private", false, false, "", true, true,
    ),
    (
        false, false, "viewer", "lock", "Private", false, false, "", false, false,
    ),
    (
        false,
        true,
        "owner",
        "globe",
        "Public",
        true,
        true,
        "Make private",
        false,
        true,
    ),
    (
        false, true, "editor", "globe", "Public", true, false, "", true, true,
    ),
    (
        false, true, "viewer", "globe", "Public", true, false, "", false, false,
    ),
    (
        true,
        false,
        "owner",
        "folder-open",
        "Local file",
        false,
        true,
        "Make public",
        false,
        true,
    ),
    (
        true,
        false,
        "editor",
        "folder-open",
        "Local file",
        false,
        false,
        "",
        true,
        true,
    ),
    (
        true,
        false,
        "viewer",
        "folder-open",
        "Local file",
        false,
        false,
        "",
        false,
        false,
    ),
    (
        true,
        true,
        "owner",
        "folder-open",
        "Local file",
        true,
        true,
        "Make private",
        false,
        true,
    ),
    (
        true,
        true,
        "editor",
        "folder-open",
        "Local file",
        true,
        false,
        "",
        true,
        true,
    ),
    (
        true,
        true,
        "viewer",
        "folder-open",
        "Local file",
        true,
        false,
        "",
        false,
        false,
    ),
];

// (title input, description input, title, description, the PATCH body's (title, description))
const INFO_SUBMITS: &[InfoSubmit] = &[
    ("T", "D", "T", "D", None),
    ("  New  ", " d ", "T", "D", Some(("New", "d"))),
    ("   ", "D2", "T", "D", None),
    ("T", "", "T", "", None),
    ("T", " ", "T", "", None),
    ("T ", "D\n", "T", "D", None),
    ("\u{feff}X\u{3000}", "", "T", "", Some(("X", ""))),
    ("T", "Other", "T", "D", Some(("T", "Other"))),
];

const ERROR_TEXTS: &[(Option<u16>, &str, &str)] = &[
    (Some(400), "Title is too long", "Title is too long"),
    (Some(409), "Playlist changed", "Playlist changed"),
    (Some(400), "{\"error\":\"x\"}", "F"),
    (Some(400), "", "F"),
    (Some(401), "no", "F"),
    (Some(404), "Not found", "F"),
    (Some(500), "boom", "F"),
    (None, "x", "F"),
];

// (revision sent, answer status, answer body, kept, the error flashed)
const MUTATES: &[Mutate] = &[
    (Some(3.0), 200, r#"{"revision":4}"#, true, None),
    (Some(3.0), 200, r#"{"revision":5}"#, false, None),
    (Some(3.0), 200, r#"{"revision":"4"}"#, false, None),
    (Some(3.0), 200, r#""#, false, None),
    (None, 200, r#"{"revision":1}"#, false, None),
    (
        Some(3.0),
        401,
        r#"Not yours"#,
        false,
        Some("You can't edit this playlist anymore."),
    ),
    (
        Some(3.0),
        400,
        r#"Title is too long"#,
        false,
        Some("Title is too long"),
    ),
    (
        Some(3.0),
        409,
        r#"{"x":1}"#,
        false,
        Some("Couldn't save the change, the playlist was reloaded."),
    ),
    (
        Some(3.0),
        500,
        r#"boom"#,
        false,
        Some("Couldn't save the change, the playlist was reloaded."),
    ),
];

const GO_FAILURES: &[(&str, Option<u16>, &str)] = &[
    (
        "player",
        Some(400),
        "Log in on BeatLeader to watch your own scores.",
    ),
    (
        "player",
        Some(500),
        "Couldn't load the scores for this map.",
    ),
    (
        "nomods",
        Some(400),
        "Couldn't load the scores for this map.",
    ),
    ("top", None, "Couldn't load the scores for this map."),
    ("player", None, "Couldn't load the scores for this map."),
];
