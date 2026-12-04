//! The map: the played difficulty, the CustomLevels folder, the map folder mirror, the zips in fallback order and a
//! local folder.

use std::path::{Path, PathBuf};

use bsr_player::Player;
use bsr_shell_core::query::{self, DifficultySet};
use bsr_shell_core::sources;
use serde::Deserialize;
use serde_json::Value;

use super::downloads::{LocalFind, LocalRetry, ZipDownload};
use super::{Loader, LocalMap, Song, Want};
use crate::net::{json, Cache, Net};

/// bsr-player's map info.
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct MapInfo {
    #[serde(deserialize_with = "json::opt_string")]
    pub(super) environment: Option<String>,
    /// [name, path in the mirrored folder]: Info.dat's and the played difficulty's files.
    #[serde(deserialize_with = "json::values")]
    pub(super) files: Vec<Value>,
    #[serde(deserialize_with = "json::opt_string")]
    cover_image_filename: Option<String>,
    #[serde(deserialize_with = "json::opt_string")]
    song_filename: Option<String>,
}

/// A `files` entry's name and mirrored path.
pub(super) fn file_entry(entry: &Value) -> (&str, &str) {
    (
        entry[0].as_str().unwrap_or(""),
        entry[1].as_str().unwrap_or(""),
    )
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct SetEntry {
    #[serde(deserialize_with = "json::string")]
    characteristic: String,
    #[serde(deserialize_with = "json::list")]
    difficulties: Vec<DifficultyEntry>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct DifficultyEntry {
    #[serde(deserialize_with = "json::string")]
    difficulty: String,
    #[serde(deserialize_with = "json::integer")]
    rank: i64,
    #[serde(deserialize_with = "json::opt_string")]
    label: Option<String>,
}

/// The loaded map's difficulty sets.
pub(super) fn sets_of(player: &Player) -> Option<Vec<DifficultySet>> {
    let sets: Vec<SetEntry> = json::parse_list(player.map_difficulties().as_bytes())?;
    Some(
        sets.into_iter()
            .map(|s| DifficultySet {
                characteristic: s.characteristic,
                difficulties: s
                    .difficulties
                    .into_iter()
                    .map(|d| query::Difficulty {
                        difficulty: d.difficulty,
                        rank: d.rank as i32,
                        label: d.label,
                    })
                    .collect(),
            })
            .collect(),
    )
}

/// Case-insensitive, one subfolder level deep.
pub fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    let exact = dir.join(name);
    if exact.is_file() {
        return Some(exact);
    }
    let lower = name.to_lowercase().replace('\\', "/");
    let (sub, file) = match lower.rsplit_once('/') {
        Some((s, f)) => (Some(s.to_owned()), f.to_owned()),
        None => (None, lower.clone()),
    };
    let base = match sub {
        Some(s) => std::fs::read_dir(dir)
            .ok()?
            .flatten()
            .find(|e| e.file_name().to_string_lossy().to_lowercase() == s)?
            .path(),
        None => dir.to_owned(),
    };
    std::fs::read_dir(&base)
        .ok()?
        .flatten()
        .find(|e| e.file_name().to_string_lossy().to_lowercase() == file)
        .map(|e| e.path())
}

impl Loader {
    /// The preview's played difficulty.
    pub(super) fn choose(
        &mut self,
        player: &mut Player,
        sets: &[DifficultySet],
    ) -> Result<(), String> {
        let Some(p) = &mut self.preview else {
            return Ok(());
        };
        let pick = query::pick_difficulty(sets, p.mode.as_deref(), p.difficulty.as_deref())
            .ok_or("This map has no playable difficulty.")?;
        p.chosen = true;
        self.sets = sets.to_vec();
        self.pick = Some(pick.clone());
        self.mode = pick.characteristic;
        self.difficulty = pick.difficulty;
        player.set_played(&self.mode, &self.difficulty);
        Ok(())
    }

    pub(super) fn choose_from_info(&mut self, player: &mut Player) -> Result<(), String> {
        if !self.preview_unchosen() {
            return Ok(());
        }
        match sets_of(player) {
            Some(sets) => self.choose(player, &sets),
            None => Ok(()),
        }
    }

    /// A preview whose difficulty is not chosen yet.
    pub(super) fn preview_unchosen(&self) -> bool {
        self.preview.as_ref().is_some_and(|p| !p.chosen)
    }

    pub(super) fn set_environment(&mut self, scene: Option<String>) {
        if self.environment.is_none() {
            self.environment = Some(scene.unwrap_or_default());
            self.mark("environment");
        }
    }

    pub(super) fn environment_from_zip(&mut self, player: &Player) {
        if self.environment.is_some() {
            return;
        }
        if let Some(env) = player.environment() {
            self.set_environment(Some(env));
        }
    }

    /// `folder`: the mirror's folder URL when known (Some(None): none, the zips only).
    pub(super) fn load_map(
        &mut self,
        net: &mut Net,
        hash: &str,
        folder: Option<Option<String>>,
        mode: &str,
        difficulty: &str,
    ) {
        if self.map_requested {
            return;
        }
        self.map_requested = true;
        if !mode.is_empty() {
            self.mode = mode.to_owned();
            self.difficulty = difficulty.to_owned();
        }
        let folder = if self.mirror { folder } else { Some(None) };
        // The CustomLevels folder first; the network when the map is not there.
        let id = sources::normalize_hash(hash);
        if id.len() >= 40 {
            if let Some(root) = self.custom_levels.clone() {
                self.status = "local map".into();
                self.mark("customLevelsSearch");
                self.local_find = Some(LocalFind {
                    rx: crate::local_maps::by_hash::spawn_find(
                        root,
                        id.clone(),
                        self.hash_cache.clone(),
                    ),
                    hash: hash.to_owned(),
                    folder,
                });
                return;
            }
        }
        self.load_map_net(net, hash, folder);
    }

    /// A 40-character hash from the map folder mirror (else /map/hash), falling back to BeatSaver's zips; other hashes
    /// from BeatLeader's song CDN.
    pub(super) fn load_map_net(
        &mut self,
        net: &mut Net,
        hash: &str,
        folder: Option<Option<String>>,
    ) {
        let id = sources::normalize_hash(hash);
        if id.len() >= 40 {
            self.map_lookup = Some(hash.to_owned());
            let key = id[..40].to_owned();
            self.map_hash = Some(key.to_lowercase());
            self.cover_zips = sources::beatsaver_zips(&key).to_vec();
            match folder {
                Some(Some(f)) => self.fetch_folder(net, &f),
                Some(None) => self.zip_fallbacks(net, &key),
                None => {
                    let r = net.get(
                        &sources::map_by_hash_url(self.api, &key),
                        Cache::Mutable,
                        false,
                    );
                    self.pending.insert(r, Want::MapFolderLookup(key));
                }
            }
        } else {
            let zip = sources::songs_cdn_zip(hash);
            self.cover_zips = vec![zip.clone()];
            match folder {
                Some(Some(f)) => self.fetch_folder(net, &f),
                _ => {
                    let r = net.get(&zip, Cache::Immutable, false);
                    self.pending.insert(r, Want::Zip(Vec::new()));
                }
            }
        }
    }

    /// The map's downloads failed: the CustomLevels folder is searched once more (a map saved meanwhile is found).
    pub(super) fn map_net_failed(&mut self, message: String) {
        let hash = self.map_lookup.clone().filter(|_| !self.local_retried);
        let id = hash
            .as_deref()
            .map(sources::normalize_hash)
            .unwrap_or_default();
        match (self.custom_levels.clone(), id.len() >= 40) {
            (Some(root), true) => {
                self.local_retried = true;
                self.mark("customLevelsRetry");
                self.local_retry = Some(LocalRetry {
                    rx: crate::local_maps::by_hash::spawn_find(root, id, self.hash_cache.clone()),
                    message,
                });
            }
            _ => self.fail(&message),
        }
    }

    pub(super) fn zip_fallbacks(&mut self, net: &mut Net, key: &str) {
        let r = net.get(&sources::beatsaver_by_hash(key), Cache::Mutable, false);
        self.pending
            .insert(r, Want::BeatSaverVersions(key.to_owned()));
    }

    pub(super) fn fetch_zip(&mut self, net: &mut Net, mut fallbacks: Vec<String>) {
        self.status = "map zip".into();
        if fallbacks.is_empty() {
            self.map_net_failed("Map was not found".into());
            return;
        }
        let url = fallbacks.remove(0);
        // Inflated entry by entry as it downloads, with downloadFilesFirst too (only the song waits then).
        self.zip_download = Some(ZipDownload {
            rx: net.stream(&url),
            url,
            fallbacks,
            bytes: Vec::new(),
        });
    }

    /// Info.dat, then the played difficulty's files at their mirrored paths, then the song.
    pub(super) fn fetch_folder(&mut self, net: &mut Net, folder: &str) {
        self.status = "map folder".into();
        let folder = if folder.ends_with('/') {
            folder.to_owned()
        } else {
            format!("{folder}/")
        };
        self.folder_url = Some(folder.clone());
        let r = net.get(&format!("{folder}info.dat"), Cache::Immutable, false);
        self.pending.insert(r, Want::FolderInfo);
    }

    pub(super) fn folder_failed(&mut self, player: &mut Player, net: &mut Net, why: &str) {
        eprintln!("the mirrored map did not load ({why}): the zip follows");
        player.map_reset();
        self.environment = None;
        self.folder_url = None;
        self.pending
            .retain(|_, w| !matches!(w, Want::FolderFile(_) | Want::FolderSong));
        // The zip's song replaces the folder's streamed one.
        self.song_download = None;
        self.song_pieces = None;
        self.song_renew |= std::mem::take(&mut self.song_streamed);
        let key = self
            .cover_zips
            .first()
            .and_then(|z| z.rsplit('/').next())
            .map(|f| f.trim_end_matches(".zip").to_owned())
            .unwrap_or_default();
        self.zip_fallbacks(net, &key);
    }

    /// A local map folder; `song` false: a reload in place keeps the song.
    pub(super) fn load_local(
        &mut self,
        player: &mut Player,
        dir: &Path,
        song: bool,
    ) -> Result<(), String> {
        self.status = "local map".into();
        let info_path = find_file(dir, "Info.dat")
            .ok_or_else(|| format!("The folder {} holds no map (no Info.dat).", dir.display()))?;
        let info_bytes = std::fs::read(&info_path).map_err(|e| e.to_string())?;
        player.map_file("Info.dat", &info_bytes);
        self.choose_from_info(player)?;
        let info_text = player.map_info(&info_bytes).map_err(|e| e.0)?;
        let info: MapInfo =
            json::from_value(serde_json::from_str::<Value>(&info_text).map_err(|e| e.to_string())?);
        self.mark("mapInfo");
        self.set_environment(info.environment.clone());
        let mut watched = vec![info_path];
        for entry in &info.files {
            let (name, _) = file_entry(entry);
            if let Some(p) = find_file(dir, name) {
                if let Ok(bytes) = std::fs::read(&p) {
                    player.map_file(name, &bytes);
                }
                watched.push(p);
            }
        }
        if let Some(cover) = info
            .cover_image_filename
            .as_deref()
            .filter(|c| !c.is_empty())
        {
            if let Some(Ok(bytes)) = find_file(dir, cover).map(std::fs::read) {
                player.map_file(cover, &bytes);
            }
        }
        player.map_files_done();
        self.mark("mapFiles");
        self.local = Some(LocalMap {
            dir: dir.to_owned(),
            watched,
        });
        if song {
            let bytes = info
                .song_filename
                .as_deref()
                .and_then(|n| find_file(dir, n))
                .and_then(|p| std::fs::read(p).ok());
            self.song = Some(bytes.map_or(Song::None, Song::Bytes));
        }
        self.map_complete = true;
        self.map_done(player);
        Ok(())
    }

    /// A streamed song's map is complete once the song's URL is handed; else once the whole song is in (FolderSong).
    pub(super) fn folder_files_done(&mut self, player: &mut Player) {
        if self.song_streamed {
            self.map_complete = true;
        }
        self.map_done(player);
    }
}
