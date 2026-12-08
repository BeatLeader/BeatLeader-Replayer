use crate::incoming::same_file;
use crate::session::{environment_scene, played_environment};
use crate::{to_err, Error, Player};
use bsr_format::mirror;
use bsr_format::package::{LoadError, MapFiles};
use bsr_format::zip::{ZipEntry, ZipStream};
use serde_json::json;

impl Player {
    pub fn map_chroma_capability(&self) -> String {
        let incoming = &self.incoming;
        let Some(Ok(info)) = incoming.map.info() else {
            return "null".into();
        };
        let Some((_, d)) = info.find_difficulty(&incoming.mode, &incoming.difficulty) else {
            return "null".into();
        };
        let (req, sug) = (d.requirements(info.format), d.suggestions(info.format));
        let required = req.iter().any(|s| s == "Chroma");
        let suggested = sug.iter().any(|s| s == "Chroma");
        let legacy = req
            .iter()
            .chain(sug.iter())
            .any(|s| s == "Chroma Lighting Events");
        let active = bsr_game::level::Mods::chroma_runs(&req, &sug, &self.chroma);
        json!({"required": required, "suggested": suggested, "legacy": legacy, "active": active})
            .to_string()
    }

    pub fn map_cover(&self) -> Option<Vec<u8>> {
        let incoming = &self.incoming;
        let info = incoming.map.info()?.ok()?;
        if info.cover_image_filename.is_empty() {
            return None;
        }
        let name = info.cover_image_filename;
        incoming
            .map
            .entries()
            .iter()
            .find(|e| same_file(&e.name, &name))
            .map(|e| e.data.clone())
    }

    pub fn map_cover_name(&self) -> String {
        self.incoming
            .map
            .info()
            .and_then(|i| i.ok())
            .map(|i| i.cover_image_filename)
            .unwrap_or_default()
    }

    pub fn map_extra_file(&self, name: &str) -> Option<Vec<u8>> {
        self.incoming.map.resolve(name).map(|e| e.data.clone())
    }

    /// Heck's SettingsSetter reads only `_settings`.
    pub fn map_settings(&self) -> String {
        let incoming = &self.incoming;
        let Some(Ok(info)) = incoming.map.info() else {
            return "null".into();
        };
        let Some((_, d)) = info.find_difficulty(&incoming.mode, &incoming.difficulty) else {
            return "null".into();
        };
        let cd = d
            .custom_data
            .as_ref()
            .and_then(|r| serde_json::from_str::<serde_json::Value>(r.get()).ok());
        let settings = cd
            .map(|v| v["_settings"].clone())
            .unwrap_or(serde_json::Value::Null);
        json!({"difficulty": d.difficulty, "settings": settings}).to_string()
    }

    pub fn map_difficulties(&self) -> String {
        let Some(Ok(info)) = self.incoming.map.info() else {
            return "null".into();
        };
        let sets: Vec<serde_json::Value> = info
            .difficulty_sets
            .iter()
            .map(|set| {
                let diffs: Vec<serde_json::Value> = set
                    .difficulties
                    .iter()
                    .map(|d| {
                        let label = d
                            .custom_data
                            .as_ref()
                            .and_then(|c| serde_json::from_str::<serde_json::Value>(c.get()).ok())
                            .and_then(|v| v.get("_difficultyLabel").or_else(|| v.get("difficultyLabel")).and_then(|l| l.as_str()).map(str::to_owned));
                        json!({"difficulty": d.difficulty, "rank": d.difficulty_rank, "label": label})
                    })
                    .collect();
                json!({"characteristic": set.characteristic, "difficulties": diffs})
            })
            .collect();
        serde_json::Value::Array(sets).to_string()
    }

    pub fn set_played(&mut self, mode: &str, difficulty: &str) {
        if mode != self.incoming.mode || difficulty != self.incoming.difficulty {
            self.kept_map = None;
        }
        self.incoming.mode = mode.to_owned();
        self.incoming.difficulty = difficulty.to_owned();
    }

    pub fn map_info(&mut self, bytes: &[u8]) -> Result<String, Error> {
        let incoming = &mut self.incoming;
        incoming.map.insert(ZipEntry {
            name: "Info.dat".into(),
            data: bytes.to_vec(),
            crc_ok: true,
        });
        let needed = incoming
            .map
            .needed_files(&incoming.mode, &incoming.difficulty)
            .ok_or_else(|| Error::new("no info"))?
            .map_err(to_err)?;
        let info = incoming.map.info().unwrap().map_err(to_err)?;
        let files: Vec<_> = mirror::files(&needed)
            .into_iter()
            .map(|f| json!([f.name, f.path]))
            .collect();
        let env = info
            .find_difficulty(&incoming.mode, &incoming.difficulty)
            .map(|(set, diff)| {
                environment_scene(&info, &set.characteristic, diff.environment_name_idx)
            })
            .unwrap_or_default();
        Ok(json!({
            "files": files, "environment": env, "songFilename": info.song_filename, "songDuration": info.song_duration,
            "songName": info.song_name, "bpm": info.beats_per_minute, "coverImageFilename": info.cover_image_filename,
        })
        .to_string())
    }

    pub fn map_reset(&mut self) {
        let incoming = &mut self.incoming;
        incoming.map = MapFiles::new();
        incoming.zip = None;
        incoming.zip_entries = 0;
        incoming.song_name = None;
        incoming.song_sent = 0;
        incoming.song_done = false;
    }

    pub fn environment(&self) -> Option<String> {
        let incoming = &self.incoming;
        if incoming.mode.is_empty() {
            return None;
        }
        played_environment(&incoming.map, &incoming.mode, &incoming.difficulty)
    }

    pub fn map_file(&mut self, name: &str, bytes: &[u8]) {
        self.incoming.map.insert(ZipEntry {
            name: name.to_owned(),
            data: bytes.to_vec(),
            crc_ok: true,
        });
    }

    pub fn map_files_done(&mut self) {
        self.incoming.map.set_complete();
    }

    pub fn map_zip_push(&mut self, bytes: &[u8]) -> Result<u32, Error> {
        let incoming = &mut self.incoming;
        let zip = incoming.zip.get_or_insert_with(ZipStream::new);
        zip.push(bytes).map_err(to_err)?;
        for e in zip.take_entries() {
            incoming.zip_entries += 1;
            incoming.map.insert(e);
        }
        incoming.track_song();
        Ok(incoming.zip_entries as u32)
    }

    pub fn map_zip_end(&mut self) -> Result<(), Error> {
        let incoming = &mut self.incoming;
        if let Some(zip) = incoming.zip.take() {
            for e in zip.finish().map_err(to_err)? {
                incoming.zip_entries += 1;
                incoming.map.insert(e);
            }
        }
        incoming.map.set_complete();
        incoming.track_song();
        Ok(())
    }

    pub fn map_ready(&self) -> Result<bool, Error> {
        let incoming = &self.incoming;
        if incoming.mode.is_empty() {
            return Ok(false);
        }
        incoming
            .map
            .ready(&incoming.mode, &incoming.difficulty)
            .map_err(|e: LoadError| to_err(e))
    }

    pub fn song_bytes(&mut self) -> Option<Vec<u8>> {
        let incoming = &mut self.incoming;
        let data: &[u8] = match (&incoming.song_name, &incoming.zip) {
            (Some(name), Some(zip)) => match zip.current_entry() {
                Some((n, data)) if n == name => data,
                _ => incoming.map.get(name).map(|e| e.data.as_slice())?,
            },
            (Some(name), None) => incoming.map.get(name).map(|e| e.data.as_slice())?,
            _ => return None,
        };
        if data.len() <= incoming.song_sent {
            return None;
        }
        let out = data[incoming.song_sent..].to_vec();
        incoming.song_sent = data.len();
        Some(out)
    }

    pub fn song_done(&self) -> bool {
        self.incoming.song_done
            && self
                .incoming
                .song_name
                .as_ref()
                .and_then(|n| self.incoming.map.get(n))
                .is_some_and(|e| e.data.len() == self.incoming.song_sent)
    }

    pub fn song_restart(&mut self) -> bool {
        std::mem::take(&mut self.incoming.song_restart)
    }

    pub fn take_song(&mut self) -> Option<Vec<u8>> {
        let info = &self.session.as_ref()?.map.info;
        self.incoming.map.song_entry(info).map(|e| e.data.clone())
    }
}
