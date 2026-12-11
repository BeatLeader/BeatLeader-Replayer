#![cfg_attr(not(windows), allow(dead_code))]

use super::instance_switch;

pub(in crate::platform) const APP_NAME: &str = "Beat Saber Replayer";

pub(in crate::platform) struct FileType {
    pub(in crate::platform) progid: &'static str,
    pub(in crate::platform) name: &'static str,
    /// Taken as the default where no other program holds them.
    pub(in crate::platform) default_for: &'static [&'static str],
    pub(in crate::platform) open_with_for: &'static [&'static str],
}

impl FileType {
    pub(in crate::platform) fn extensions(&self) -> impl Iterator<Item = &'static str> {
        self.default_for
            .iter()
            .chain(self.open_with_for.iter())
            .copied()
    }
}

/// ProgIDs in the Vendor.Component.Version form.
pub(in crate::platform) const FILE_TYPES: [FileType; 3] = [
    FileType {
        progid: "BeatLeaderReplays.bsor.1",
        name: "Beat Saber replay",
        default_for: &[".bsor"],
        open_with_for: &[".bsortemp"],
    },
    FileType {
        progid: "BeatLeaderReplays.bsorlist.1",
        name: "BeatLeader replay playlist",
        default_for: &[".bsorlist"],
        open_with_for: &[],
    },
    FileType {
        progid: "BeatLeaderReplays.bplist.1",
        name: "Beat Saber playlist",
        default_for: &[],
        open_with_for: &[".bplist"],
    },
];
pub(in crate::platform) const URL_PROGID: &str = "BeatLeaderReplays.url.1";
/// The value on every key Set up creates: Remove deletes only marked keys.
pub(in crate::platform) const MARK: &str = "BeatLeaderReplays";
pub(in crate::platform) const CAPABILITIES: &str = "Software\\BeatLeader\\Replays\\Capabilities";

pub(in crate::platform) struct Commands {
    pub(in crate::platform) open_files: String,
    pub(in crate::platform) open_link: String,
    pub(in crate::platform) icon: String,
}

pub(in crate::platform) fn commands(exe: &str, instance: Option<&str>) -> Commands {
    let switch = instance_switch(instance);
    Commands {
        open_files: format!("\"{exe}\" {switch}--open \"%1\""),
        open_link: format!("\"{exe}\" {switch}--url \"%1\""),
        icon: format!("\"{exe}\",0"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_commands() {
        let c = commands(r"C:\Apps\Beat Saber Replayer\Beat Saber Replayer.exe", None);
        assert_eq!(
            c.open_files,
            r#""C:\Apps\Beat Saber Replayer\Beat Saber Replayer.exe" --open "%1""#
        );
        assert_eq!(
            c.open_link,
            r#""C:\Apps\Beat Saber Replayer\Beat Saber Replayer.exe" --url "%1""#
        );
        assert_eq!(
            c.icon,
            r#""C:\Apps\Beat Saber Replayer\Beat Saber Replayer.exe",0"#
        );
        assert_eq!(
            commands("x.exe", Some("links1")).open_files,
            r#""x.exe" --instance-name links1 --open "%1""#
        );
        assert_eq!(
            commands("x.exe", Some("default")).open_link,
            r#""x.exe" --url "%1""#
        );
        let exts: Vec<&str> = FILE_TYPES.iter().flat_map(FileType::extensions).collect();
        assert_eq!(exts, [".bsor", ".bsortemp", ".bsorlist", ".bplist"]);
        assert!(
            FILE_TYPES
                .iter()
                .all(|t| !t.default_for.contains(&".bplist")),
            ".bplist is never claimed as a default"
        );
    }
}
