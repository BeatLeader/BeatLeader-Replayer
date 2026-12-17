use std::path::{Path, PathBuf};

const NAME_CHARS: usize = 120;

/// `<folder>/<title>.<extension>`, numbered " (2)", " (3)"... past the files on disk and those `taken`.
pub(super) fn free_path(
    folder: &Path,
    title: &str,
    extension: &str,
    taken: impl Fn(&Path) -> bool,
) -> PathBuf {
    let name = file_name(title);
    (1..)
        .map(|n| {
            let file = if n == 1 {
                format!("{name}.{extension}")
            } else {
                format!("{name} ({n}).{extension}")
            };
            folder.join(file)
        })
        .find(|path| !path.exists() && !taken(path))
        .expect("a free name")
}

/// A title as a file name on every system: no path or reserved characters, no trailing dots or spaces.
fn file_name(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => ' ',
            c => c,
        })
        .take(NAME_CHARS)
        .collect();
    let trimmed = cleaned.trim().trim_end_matches(['.', ' ']);
    if trimmed.is_empty() {
        "Replay".to_owned()
    } else {
        trimmed.to_owned()
    }
}

/// The system's videos folder, else the home folder.
pub(crate) fn default_folder() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_default();
    let videos = home.join(if cfg!(target_os = "macos") {
        "Movies"
    } else {
        "Videos"
    });
    if videos.is_dir() { videos } else { home }.join("Beat Saber replays")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_safe() {
        assert_eq!(file_name("a/b: c?"), "a_b_ c_");
        assert_eq!(file_name("  name. . "), "name");
        assert_eq!(file_name("..."), "Replay");
        assert_eq!(file_name(&"x".repeat(300)).len(), NAME_CHARS);
        assert_eq!(file_name("a\tb\u{7f}c"), "a b c");
        assert_eq!(
            file_name("Player - Song <3 (Expert+)"),
            "Player - Song _3 (Expert+)"
        );
    }

    #[test]
    fn paths_are_numbered_past_taken_ones() {
        // Beside the test binary, unique per run.
        let folder = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!(
                "bsr-file-name-test-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        std::fs::create_dir_all(&folder).unwrap();
        let first = folder.join("Song.mp4");
        assert_eq!(free_path(&folder, "Song", "mp4", |_| false), first);
        std::fs::write(&first, b"").unwrap();
        let second = folder.join("Song (2).mp4");
        assert_eq!(free_path(&folder, "Song", "mp4", |_| false), second);
        assert_eq!(
            free_path(&folder, "Song", "mp4", |path| path == second),
            folder.join("Song (3).mp4")
        );
        assert_eq!(
            free_path(&folder, "Song", "gif", |_| false),
            folder.join("Song.gif")
        );
    }
}
