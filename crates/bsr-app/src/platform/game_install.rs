#![cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]

use std::path::{Path, PathBuf};

const BEAT_SABER_APP_ID: &str = "620980";

/// Steam's own folder and libraryfolders.vdf's libraries, the one holding Beat Saber first.
fn vdf_libraries(steam: &Path, vdf: &str) -> Vec<PathBuf> {
    let mut libraries: Vec<(PathBuf, bool)> = vec![(steam.to_owned(), false)];
    for line in vdf.lines() {
        let parts: Vec<&str> = line.split('"').collect();
        // `"path"		"D:\\SteamLibrary"` and, in its "apps" block, `"620980"		"<size>"`
        if parts.len() >= 4 && parts[1] == "path" {
            libraries.push((PathBuf::from(parts[3].replace("\\\\", "\\")), false));
        } else if parts.len() >= 2 && parts[1] == BEAT_SABER_APP_ID {
            if let Some(library) = libraries.last_mut() {
                library.1 = true;
            }
        }
    }
    libraries.sort_by_key(|library| !library.1);
    libraries.into_iter().map(|(path, _)| path).collect()
}

/// Beat Saber in one of a Steam root's libraries.
pub(super) fn steam_game(steam: &Path) -> Option<PathBuf> {
    let vdf = std::fs::read_to_string(steam.join("steamapps").join("libraryfolders.vdf"))
        .unwrap_or_default();
    vdf_libraries(steam, &vdf)
        .into_iter()
        .map(|library| library.join("steamapps").join("common").join("Beat Saber"))
        .find(|game| game.join("Beat Saber_Data").is_dir())
}

/// The most recently changed install in BSManager's BSInstances.
pub(super) fn newest_bsmanager_game(instances: &Path) -> Option<PathBuf> {
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(instances)
        .ok()?
        .flatten()
        .filter(|e| e.path().join("Beat Saber_Data").is_dir())
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    found.sort();
    found.pop().map(|(_, path)| path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steam_libraries_with_beat_saber_first() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"C:\\\\Program Files (x86)\\\\Steam\"\n\t\t\"apps\"\n\t\t{\n\t\t\t\"228980\"\t\t\"1\"\n\t\t}\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"D:\\\\SteamLibrary\"\n\t\t\"apps\"\n\t\t{\n\t\t\t\"620980\"\t\t\"5\"\n\t\t}\n\t}\n}\n";
        let l = vdf_libraries(Path::new("C:/Steam"), vdf);
        assert_eq!(l[0], PathBuf::from("D:\\SteamLibrary"));
        assert_eq!(l.len(), 3);
    }

    #[test]
    fn steam_libraries_on_linux() {
        let vdf = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"/home/u/.local/share/Steam\"\n\t\t\"apps\"\n\t\t{\n\t\t\t\"1493710\"\t\t\"1\"\n\t\t}\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"/mnt/games/SteamLibrary\"\n\t\t\"apps\"\n\t\t{\n\t\t\t\"620980\"\t\t\"5\"\n\t\t}\n\t}\n}\n";
        let l = vdf_libraries(Path::new("/home/u/.local/share/Steam"), vdf);
        assert_eq!(l[0], PathBuf::from("/mnt/games/SteamLibrary"));
        assert_eq!(l.len(), 3);
    }
}
