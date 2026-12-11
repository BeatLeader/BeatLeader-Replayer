#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use super::instance_switch;

pub(in crate::platform) const DESKTOP_ID: &str = "com.beatleader.replay.desktop";
pub(in crate::platform) const MIME_TYPES: [&str; 4] = [
    "application/x-bsor",
    "application/x-bsorlist",
    "application/x-bplist",
    "x-scheme-handler/beatleader-replays",
];
pub(in crate::platform) const MARK_KEY: &str = "X-BeatLeader-Replays-Registered";
pub(in crate::platform) const MIME_PACKAGE: &str =
    include_str!("../../../linux/com.beatleader.replay.xml");

/// A path as one word of Exec: `%` doubled, quoted only when it holds a reserved character (xdg-utils' generic xdg-open
/// takes Exec's first word as it is, quotes included).
pub(in crate::platform) fn exec_quote(path: &str) -> String {
    if !path.chars().any(|c| " \t\n\"'\\><~|&;$*?#()`".contains(c)) {
        return path.replace('%', "%%");
    }
    let mut quoted = String::from("\"");
    for c in path.chars() {
        match c {
            '"' | '`' | '$' => {
                quoted.push_str("\\\\");
                quoted.push(c);
            }
            '\\' => quoted.push_str("\\\\\\\\"),
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    quoted
}

pub(in crate::platform) fn desktop_entry(
    exe: &str,
    instance: Option<&str>,
    version: &str,
) -> String {
    let try_exec = exe.replace('\\', "\\\\");
    format!(
        "[Desktop Entry]\nType=Application\nName=Beat Saber Replayer\nGenericName=Beat Saber replay viewer\nComment=Watch BeatLeader replays and preview Beat Saber maps\nExec={} {}--open %U\nTryExec={try_exec}\nIcon=com.beatleader.replay\nTerminal=false\nCategories=Game;\nKeywords=Beat Saber;BeatLeader;replay;bsor;\nMimeType={};\nStartupWMClass=com.beatleader.replay\n{MARK_KEY}={version}\n",
        exec_quote(exe),
        instance_switch(instance),
        MIME_TYPES.join(";")
    )
}

/// Without the lines naming `desktop_id` as a default: a key whose values were only ours goes, a list keeps its other
/// values.
pub(in crate::platform) fn mimeapps_without(text: &str, desktop_id: &str) -> String {
    let mut out = String::new();
    let mut section = String::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            section = trimmed.to_owned();
        } else if section == "[Default Applications]" || section == "[Added Associations]" {
            if let Some((key, values)) = trimmed.split_once('=') {
                if values.split(';').any(|x| x.trim() == desktop_id) {
                    let rest: Vec<&str> = values
                        .split(';')
                        .map(str::trim)
                        .filter(|x| !x.is_empty() && *x != desktop_id)
                        .collect();
                    if !rest.is_empty() {
                        out.push_str(&format!("{}={};\n", key.trim(), rest.join(";")));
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

/// The first entry of [Default Applications].
pub(in crate::platform) fn mimeapps_default(text: &str, mime: &str) -> Option<String> {
    let mut in_defaults = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_defaults = trimmed == "[Default Applications]";
        } else if in_defaults {
            if let Some((key, values)) = trimmed.split_once('=') {
                if key.trim() == mime {
                    return values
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

/// With `desktop_id` as the default of `mimes`, [Default Applications] made when missing (xdg-mime's own edit, for when
/// xdg-mime is absent).
pub(in crate::platform) fn mimeapps_with(text: &str, desktop_id: &str, mimes: &[&str]) -> String {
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
    for mime in mimes {
        let entry = format!("{mime}={desktop_id};");
        match (start + 1..end).find(|&i| {
            lines[i]
                .split_once('=')
                .is_some_and(|(key, _)| key.trim() == *mime)
        }) {
            Some(i) => lines[i] = entry,
            None => {
                lines.insert(end, entry);
                end += 1;
            }
        }
    }
    let mut text = lines.join("\n");
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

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
            "/home/u/Apps/Beat-Saber-Replayer.AppImage",
            Some("links1"),
            "0.1.0 dev",
        );
        assert!(e.contains("\nExec=/home/u/Apps/Beat-Saber-Replayer.AppImage --instance-name links1 --open %U\n"), "{e}");
        assert!(e.contains("\nTryExec=/home/u/Apps/Beat-Saber-Replayer.AppImage\n"));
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
