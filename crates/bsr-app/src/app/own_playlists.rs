//! The app's own .bplist playlists, made by "Add to playlist".

use std::path::{Path, PathBuf};

use bsr_shell_library::playlist::{self as pl, Bplist, MapItem};
use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};

use super::playlist::item_of_map;
use super::App;
use crate::net::json;
use crate::ui::{AddTarget, Icon};

/// (file, title, maps)
#[derive(Clone, Debug, Default)]
pub struct OwnPlaylists {
    pub list: Vec<(PathBuf, String, usize)>,
}

/// Info.dat, v2 or v4.
#[derive(Default, Deserialize)]
#[serde(default)]
struct InfoDat {
    #[serde(rename = "_songName", deserialize_with = "json::opt_string")]
    song_name: Option<String>,
    #[serde(deserialize_with = "json::object")]
    song: InfoSong,
    #[serde(rename = "_levelAuthorName", deserialize_with = "json::opt_string")]
    level_author_name: Option<String>,
    #[serde(rename = "beatmapAuthors", deserialize_with = "json::object")]
    beatmap_authors: BeatmapAuthors,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct InfoSong {
    #[serde(deserialize_with = "json::opt_string")]
    title: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct BeatmapAuthors {
    #[serde(rename = "mappers", deserialize_with = "first_string")]
    first_mapper: Option<String>,
}

fn first_string<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(Value::deserialize(d)?[0].as_str().map(str::to_owned))
}

fn read_local_bplist(path: &Path, name: &str) -> Result<Bplist, String> {
    std::fs::read_to_string(path)
        .map_err(|e| e.to_string())
        .and_then(|t| pl::read_bplist(&t, name))
}

/// A new playlist's file: its title without the characters Windows refuses, numbered past existing files.
fn new_playlist_file(dir: &Path, title: &str) -> PathBuf {
    let stem: String = title
        .chars()
        .map(|c| if r#"\/:*?"<>|"#.contains(c) { '_' } else { c })
        .collect();
    let mut path = dir.join(format!("{stem}.bplist"));
    let mut number = 2;
    while path.exists() {
        path = dir.join(format!("{stem} ({number}).bplist"));
        number += 1;
    }
    path
}

impl App {
    fn playlists_dir(&self) -> PathBuf {
        let base = self
            .settings_path
            .as_ref()
            .and_then(|p| p.parent().map(PathBuf::from))
            .or_else(|| crate::platform::user_dirs().config)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("playlists")
    }

    pub(super) fn own_playlists(&self) -> OwnPlaylists {
        let mut list = Vec::new();
        if let Ok(entries) = std::fs::read_dir(self.playlists_dir()) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path
                    .extension()
                    .is_some_and(|x| x.eq_ignore_ascii_case("bplist"))
                {
                    continue;
                }
                let name = path
                    .file_name()
                    .map(|f| f.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if let Ok(Bplist::Local { title, items, .. }) = read_local_bplist(&path, &name) {
                    list.push((path, title, items.len()));
                }
            }
        }
        list.sort_by_key(|a| a.1.to_lowercase());
        OwnPlaylists { list }
    }

    /// "Add to playlist": a map with its difficulty (and the score when a replay was added) into `file`, or a new
    /// playlist named `new`.
    pub(super) fn playlist_add(
        &mut self,
        file: Option<PathBuf>,
        new: Option<String>,
        target: &AddTarget,
    ) {
        let dir = self.playlists_dir();
        let _ = std::fs::create_dir_all(&dir);
        let (path, title, author, description, mut items) = match file {
            Some(path) => match read_local_bplist(&path, "") {
                Ok(Bplist::Local {
                    title,
                    author,
                    description,
                    items,
                    ..
                }) => (path, title, author, description, items),
                _ => {
                    self.notify("That playlist could not be read", Some(Icon::ListUl));
                    return;
                }
            },
            None => {
                let title = new
                    .filter(|t| !t.trim().is_empty())
                    .unwrap_or_else(|| "My playlist".into())
                    .trim()
                    .to_owned();
                let path = new_playlist_file(&dir, &title);
                (
                    path,
                    title,
                    "Beat Saber Replayer".into(),
                    String::new(),
                    Vec::new(),
                )
            }
        };
        let difficulties = if target.difficulty.is_empty() {
            Vec::new()
        } else {
            let mode = if target.mode.is_empty() {
                "Standard".to_owned()
            } else {
                target.mode.clone()
            };
            vec![(target.difficulty.clone(), mode)]
        };
        let hash = target.hash.to_lowercase();
        if items
            .iter()
            .any(|i| i.hash == hash && i.difficulties == difficulties && i.score_id == target.score)
        {
            self.notify(&format!("Already in \"{title}\""), Some(Icon::ListUl));
            return;
        }
        items.push(MapItem {
            id: items.len() + 1,
            hash,
            key: None,
            song_name: target.song.clone(),
            level_author_name: target.mapper.clone(),
            difficulties,
            score_id: target.score.clone(),
        });
        match std::fs::write(
            &path,
            pl::write_bplist(&title, &author, &description, &items),
        ) {
            Ok(()) => {
                self.notify(&format!("Added to \"{title}\""), Some(Icon::ListUl));
                self.event("playlistAdd", json!({"file": path.display().to_string(), "hash": target.hash, "difficulty": target.difficulty, "score": target.score, "items": items.len()}));
                if self.playlist.path.as_ref() == Some(&path) {
                    if let Some(added) = items.pop() {
                        self.playlist.items.push(item_of_map(added));
                    }
                }
            }
            Err(e) => self.notify(&format!("Not added: {e}"), Some(Icon::ListUl)),
        }
    }

    /// A My maps card by its SongCore hash, without a difficulty: the hardest Standard one plays.
    pub(super) fn playlist_add_folder(
        &mut self,
        file: Option<PathBuf>,
        new: Option<String>,
        dir: &Path,
    ) {
        let Some(hash) = super::mapview::folder_hash(dir) else {
            self.notify("That folder holds no map", Some(Icon::ListUl));
            return;
        };
        let info: InfoDat = crate::load::find_file(dir, "Info.dat")
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| json::parse(t.trim_start_matches('\u{feff}').as_bytes()))
            .unwrap_or_default();
        let target = AddTarget {
            hash,
            song: info.song_name.or(info.song.title).unwrap_or_default(),
            mapper: info
                .level_author_name
                .or(info.beatmap_authors.first_mapper)
                .unwrap_or_default(),
            ..AddTarget::default()
        };
        self.playlist_add(file, new, &target);
    }

    pub(super) fn playlist_remove(&mut self, i: usize) {
        let Some(path) = self.playlist.path.clone().filter(|_| self.playlist.own) else {
            return;
        };
        let Ok(Bplist::Local {
            title,
            author,
            description,
            mut items,
            ..
        }) = read_local_bplist(&path, "")
        else {
            return;
        };
        if i >= items.len() {
            return;
        }
        items.remove(i);
        let _ = std::fs::write(
            &path,
            pl::write_bplist(&title, &author, &description, &items),
        );
        self.playlist.items.remove(i);
        if let Some((current, _)) = &mut self.playlist.current {
            if *current == i {
                self.playlist.current = None;
            } else if *current > i {
                *current -= 1;
            }
        }
        self.event("playlistRemove", json!({"item": i, "left": items.len()}));
    }

    /// What "Add to playlist" adds for the current load.
    pub(crate) fn add_target_current(&self) -> Option<AddTarget> {
        let l = self.load.as_ref()?;
        let hash = l.loader.map_hash.clone().or_else(|| self.map_view_hash())?;
        let session = l.loader.session.as_ref();
        let text = |key: &str| {
            session
                .and_then(|s| s[key].as_str())
                .unwrap_or("")
                .to_owned()
        };
        let score = l
            .loader
            .score
            .as_ref()
            .and_then(|score| json::id_of(&score["id"]))
            .or_else(|| l.score_id.clone())
            .filter(|_| !l.loader.is_preview());
        Some(AddTarget {
            hash,
            song: text("songName"),
            mapper: text("levelAuthorName"),
            difficulty: l.loader.difficulty.clone(),
            mode: if l.loader.mode.is_empty() {
                "Standard".into()
            } else {
                l.loader.mode.clone()
            },
            score,
        })
    }
}
