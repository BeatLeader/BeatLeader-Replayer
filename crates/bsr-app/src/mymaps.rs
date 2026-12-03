//! "My maps" (web/maps-folder.js): CustomLevels and CustomWIPLevels of the game install found through Steam or
//! BSManager, else of the viewer's picked folder.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use bsr_shell::mapsfolder::{self, FolderKind, MapInfo};

#[derive(Clone, Debug)]
pub struct MapCard {
    pub dir: PathBuf,
    pub folder: String,
    pub info: Option<MapInfo>,
    /// Info.dat's mtime, ms since 1970.
    pub modified: f64,
    pub cover: Option<PathBuf>,
    /// Folder, song, sub name, artist and mapper, lower case: the filter's text.
    pub hay: String,
}

#[derive(Clone, Debug)]
pub enum Listing {
    Reading,
    Ready(Arc<Vec<MapCard>>),
    Failed(String),
}

/// (CustomLevels, CustomWIPLevels), or one map's folder.
pub enum Pick {
    Levels(Option<PathBuf>, Option<PathBuf>),
    Map(PathBuf),
}

fn children(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .map(|r| {
            r.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// Case-insensitive.
fn child(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if exact.is_dir() {
        return Some(exact);
    }
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(name) && e.path().is_dir())
        .map(|e| e.path())
}

/// A picked folder: the game's folder, Beat Saber_Data, CustomWIPLevels, a folder of maps or one map.
pub fn classify(dir: &Path) -> Pick {
    let names = children(dir);
    let refs: Vec<&str> = names.iter().map(String::as_str).collect();
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    match mapsfolder::classify_folder(&name, &refs) {
        FolderKind::Map => Pick::Map(dir.to_owned()),
        FolderKind::Game => {
            let data = child(dir, "Beat Saber_Data");
            Pick::Levels(
                data.as_deref().and_then(|d| child(d, "CustomLevels")),
                data.as_deref().and_then(|d| child(d, "CustomWIPLevels")),
            )
        }
        FolderKind::Data => Pick::Levels(child(dir, "CustomLevels"), child(dir, "CustomWIPLevels")),
        FolderKind::Wip => Pick::Levels(None, Some(dir.to_owned())),
        FolderKind::Levels => Pick::Levels(Some(dir.to_owned()), None),
    }
}

#[cfg(windows)]
fn steam_game() -> Option<PathBuf> {
    let steam = crate::platform::user_registry_text(r"Software\Valve\Steam", "SteamPath")
        .map(PathBuf::from)?;
    let vdf = std::fs::read_to_string(steam.join("steamapps").join("libraryfolders.vdf"))
        .unwrap_or_default();
    vdf_libraries(&steam, &vdf)
        .into_iter()
        .map(|l| l.join("steamapps").join("common").join("Beat Saber"))
        .find(|g| g.join("Beat Saber_Data").is_dir())
}

/// Steam's own folder and libraryfolders.vdf's libraries, the one holding Beat Saber (app 620980) first.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))]
fn vdf_libraries(steam: &Path, vdf: &str) -> Vec<PathBuf> {
    let mut libraries: Vec<(PathBuf, bool)> = vec![(steam.to_owned(), false)];
    for line in vdf.lines() {
        let parts: Vec<&str> = line.split('"').collect();
        // `"path"		"D:\\SteamLibrary"` and, in its "apps" block, `"620980"		"<size>"`
        if parts.len() >= 4 && parts[1] == "path" {
            libraries.push((PathBuf::from(parts[3].replace("\\\\", "\\")), false));
        } else if parts.len() >= 2 && parts[1] == "620980" {
            if let Some(l) = libraries.last_mut() {
                l.1 = true;
            }
        }
    }
    libraries.sort_by_key(|l| !l.1);
    libraries.into_iter().map(|(l, _)| l).collect()
}

/// The most recently changed BSManager install.
#[cfg(windows)]
fn bsmanager_game() -> Option<PathBuf> {
    let root = PathBuf::from(std::env::var_os("USERPROFILE")?)
        .join("BSManager")
        .join("BSInstances");
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .filter(|e| e.path().join("Beat Saber_Data").is_dir())
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    found.sort();
    found.pop().map(|f| f.1)
}

#[cfg(windows)]
pub fn find_game() -> Option<PathBuf> {
    steam_game().or_else(bsmanager_game)
}

/// Linux Steam roots (native package, Flatpak, Snap), each once.
#[cfg(target_os = "linux")]
fn steam_roots(home: &Path) -> Vec<PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".local/share"));
    let mut out: Vec<PathBuf> = Vec::new();
    for r in [
        home.join(".steam/steam"),
        data.join("Steam"),
        home.join(".local/share/Steam"),
        home.join(".steam/debian-installation"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam"),
        home.join("snap/steam/common/.local/share/Steam"),
    ] {
        let real = std::fs::canonicalize(&r).unwrap_or(r);
        if real.is_dir() && !out.contains(&real) {
            out.push(real);
        }
    }
    out
}

/// Linux: Beat Saber under Proton in a Steam library, else the newest BSManager install.
#[cfg(target_os = "linux")]
pub fn find_game() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let roots = steam_roots(&home);
    for root in &roots {
        let vdf = std::fs::read_to_string(root.join("steamapps").join("libraryfolders.vdf"))
            .unwrap_or_default();
        if let Some(g) = vdf_libraries(root, &vdf)
            .into_iter()
            .map(|l| l.join("steamapps").join("common").join("Beat Saber"))
            .find(|g| g.join("Beat Saber_Data").is_dir())
        {
            println!(
                "{}",
                serde_json::json!({"event": "gameInstall", "via": "steam", "root": root.display().to_string(), "game": g.display().to_string()})
            );
            return Some(g);
        }
    }
    let bsm = home.join("BSManager").join("BSInstances");
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(&bsm)
        .map(|r| {
            r.flatten()
                .filter(|e| e.path().join("Beat Saber_Data").is_dir())
                .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
                .collect()
        })
        .unwrap_or_default();
    found.sort();
    let g = found.pop().map(|f| f.1);
    println!(
        "{}",
        serde_json::json!({"event": "gameInstall", "via": if g.is_some() { "bsmanager" } else { "none" }, "steamRoots": roots.iter().map(|r| r.display().to_string()).collect::<Vec<_>>(), "game": g.as_ref().map(|g| g.display().to_string())})
    );
    g
}

/// The game runs on Windows (and under Proton on Linux) only: elsewhere My maps needs a chosen folder.
#[cfg(not(any(windows, target_os = "linux")))]
pub fn find_game() -> Option<PathBuf> {
    None
}

fn ms_of(t: std::time::SystemTime) -> f64 {
    t.duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// Newest first, then by folder name (case-insensitive, then as written: localeCompare's stand-in).
pub fn read_levels(dir: &Path) -> Result<Vec<MapCard>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut out = Vec::new();
    for e in entries.flatten() {
        let path = e.path();
        if !path.is_dir() {
            continue;
        }
        let Some(info_path) = crate::load::find_file(&path, "Info.dat") else {
            continue;
        };
        let modified = std::fs::metadata(&info_path)
            .and_then(|m| m.modified())
            .map(ms_of)
            .unwrap_or(0.0);
        let info = std::fs::read(&info_path)
            .ok()
            .and_then(|b| mapsfolder::parse_info(&String::from_utf8_lossy(&b)));
        let folder = e.file_name().to_string_lossy().into_owned();
        let cover = info
            .as_ref()
            .filter(|i| !i.cover.is_empty())
            .and_then(|i| crate::load::find_file(&path, &i.cover));
        let hay = match &info {
            Some(i) => [folder.as_str(), &i.song, &i.sub, &i.artist, &i.mapper].join(" "),
            None => format!("{folder}    "),
        }
        .to_lowercase();
        out.push(MapCard {
            dir: path,
            folder,
            info,
            modified,
            cover,
            hay,
        });
    }
    out.sort_by(|a, b| {
        b.modified
            .total_cmp(&a.modified)
            .then_with(|| a.folder.to_lowercase().cmp(&b.folder.to_lowercase()))
            .then_with(|| a.folder.cmp(&b.folder))
    });
    Ok(out)
}

pub fn spawn_read(dir: PathBuf) -> Receiver<Result<Vec<MapCard>, String>> {
    let (tx, rx) = channel();
    let _ = std::thread::Builder::new()
        .name("my maps".into())
        .spawn(move || {
            let _ = tx.send(read_levels(&dir));
        });
    rx
}

pub fn matches(card: &MapCard, query: &str) -> bool {
    let q = query.to_lowercase();
    q.split_whitespace().all(|w| card.hay.contains(w))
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
