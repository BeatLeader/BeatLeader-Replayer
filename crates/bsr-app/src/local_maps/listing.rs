//! "My maps": CustomLevels and CustomWIPLevels of the game install found through Steam or BSManager, else of the
//! viewer's picked folder.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

use bsr_shell_library::mapsfolder::{self, FolderKind, MapInfo};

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

fn ms_of(t: std::time::SystemTime) -> f64 {
    t.duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// Newest first, then by folder name (case-insensitive, then as written).
fn read_levels(dir: &Path) -> Result<Vec<MapCard>, String> {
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
