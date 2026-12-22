mod export;
mod read;

use crate::doc::{Difficulty, History};
use crate::info::{DifficultyDoc, InfoDoc, SetDoc, DIFFICULTY_RANKS};
use crate::songcore::EnvironmentDefaults;
use crate::tempo::TempoMap;
use bsr_format::zip::read_zip;
use bsr_format::{Info, MapVersion};
use read::{info_file, loaded_audio, normalize, read_slot, strip_common_folder, LoadedAudio};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub struct Slot {
    pub characteristic: String,
    pub difficulty: String,
    pub doc: Difficulty,
    pub history: History,
}

/// How the map saves: v4 (Info.dat 4, a beatmap and a lightshow per difficulty, the audio data file) or v2 / v3
/// (Info.dat 2.1; every difficulty as it was loaded, v4 ones as v3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Legacy,
    V4,
}

pub struct Project {
    pub info: InfoDoc,
    pub slots: Vec<Slot>,
    pub files: Vec<(String, Vec<u8>)>,
    pub current: usize,
    pub warnings: Vec<String>,
    pub format: Format,
    /// By name: the colors a v4 save fills in for SongCore's (set by the page).
    pub environments: HashMap<String, EnvironmentDefaults>,
    /// Loaded from a v2 Info (or new): its customData has SongCore's v2 keys.
    info_v2: bool,
    replaced: Vec<String>,
    audio: Option<LoadedAudio>,
}

impl Project {
    pub fn from_zip(bytes: &[u8]) -> Result<Project, String> {
        let entries = read_zip(bytes).map_err(|e| format!("{e:?}"))?;
        Project::from_files(entries.into_iter().map(|e| (e.name, e.data)).collect())
    }

    pub fn from_files(mut files: Vec<(String, Vec<u8>)>) -> Result<Project, String> {
        strip_common_folder(&mut files);
        let info_at = info_file(&files).ok_or("This map has no Info.dat.")?;
        let info = Info::parse(&files[info_at].1).map_err(|e| format!("Info.dat: {e:?}"))?;
        let mut doc_info = InfoDoc::from_info(&info);
        let mut slots = Vec::new();
        let mut warnings = Vec::new();
        let mut replaced = vec![normalize(&files[info_at].0)];
        for set in &info.difficulty_sets {
            for d in &set.difficulties {
                match read_slot(&info, set, d, &files) {
                    Ok(read) => {
                        warnings.extend(read.warnings);
                        replaced.extend(read.replaced);
                        slots.push(read.slot);
                    }
                    Err(w) => warnings.push(w),
                }
            }
        }
        if let Some(audio) = &info.audio_data_filename {
            replaced.push(normalize(audio));
        }
        if slots.is_empty() {
            return Err("This map has no difficulty that reads.".into());
        }
        let v4 = info.format == bsr_format::info::InfoFormat::V4;
        if v4 {
            for set in &mut doc_info.sets {
                for d in &mut set.difficulties {
                    if d.filename.is_empty() {
                        d.filename = format!("{}{}.dat", d.difficulty, set.characteristic);
                    }
                }
            }
        }
        let audio = loaded_audio(
            &info,
            &files,
            TempoMap::new(doc_info.bpm, slots[0].doc.bpms.iter()),
        );
        Ok(Project {
            info: doc_info,
            slots,
            files,
            current: 0,
            warnings,
            format: if v4 { Format::V4 } else { Format::Legacy },
            environments: HashMap::new(),
            info_v2: !v4,
            replaced,
            audio,
        })
    }

    pub fn new_map(song_filename: &str, song: Vec<u8>, bpm: f64) -> Project {
        let info = InfoDoc::new_map(song_filename, bpm);
        let mut doc = Difficulty::new(MapVersion::V3);
        let id = doc.next_id();
        doc.bpms.push(id, crate::model::Bpm { b: 0.0, m: bpm });
        Project {
            info,
            slots: vec![Slot {
                characteristic: "Standard".into(),
                difficulty: "ExpertPlus".into(),
                doc,
                history: History::default(),
            }],
            files: vec![(song_filename.to_string(), song)],
            current: 0,
            warnings: Vec::new(),
            format: Format::Legacy,
            environments: HashMap::new(),
            info_v2: true,
            replaced: Vec::new(),
            audio: None,
        }
    }

    pub fn slot(&mut self) -> &mut Slot {
        &mut self.slots[self.current]
    }

    pub fn select(&mut self, characteristic: &str, difficulty: &str) -> bool {
        match self
            .slots
            .iter()
            .position(|s| s.characteristic == characteristic && s.difficulty == difficulty)
        {
            Some(i) => {
                self.current = i;
                true
            }
            None => false,
        }
    }

    pub fn tempo(&self) -> TempoMap {
        TempoMap::new(self.info.bpm, self.slots[self.current].doc.bpms.iter())
    }

    pub fn add_difficulty(
        &mut self,
        characteristic: &str,
        difficulty: &str,
        copy_from_current: bool,
    ) -> Result<(), String> {
        if self
            .slots
            .iter()
            .any(|s| s.characteristic == characteristic && s.difficulty == difficulty)
        {
            return Err("That difficulty exists.".into());
        }
        let rank = DIFFICULTY_RANKS
            .iter()
            .find(|(n, _)| *n == difficulty)
            .map(|(_, r)| *r)
            .ok_or("Unknown difficulty name.")?;
        let doc = if copy_from_current {
            self.slots[self.current].doc.clone()
        } else {
            let mut doc = Difficulty::new(MapVersion::V3);
            for bpm in self.slots[self.current]
                .doc
                .bpms
                .iter()
                .cloned()
                .collect::<Vec<_>>()
            {
                let id = doc.next_id();
                doc.bpms.push(id, bpm);
            }
            doc
        };
        let template = self.info.find(
            &self.slots[self.current].characteristic,
            &self.slots[self.current].difficulty,
        );
        let entry = DifficultyDoc {
            difficulty: difficulty.into(),
            rank,
            filename: format!("{difficulty}{characteristic}.dat"),
            njs: template.map_or(16.0, |t| t.njs),
            offset: template.map_or(0.0, |t| t.offset),
            color_scheme: template.and_then(|t| t.color_scheme),
            environment: template.and_then(|t| t.environment),
            lightshow_filename: None,
            mappers: template.map_or_else(Vec::new, |t| t.mappers.clone()),
            lighters: template.map_or_else(Vec::new, |t| t.lighters.clone()),
            custom_data: None,
        };
        match self
            .info
            .sets
            .iter_mut()
            .find(|s| s.characteristic == characteristic)
        {
            Some(set) => {
                set.difficulties.push(entry);
                set.difficulties.sort_by_key(|d| d.rank);
            }
            None => self.info.sets.push(SetDoc {
                characteristic: characteristic.into(),
                difficulties: vec![entry],
                custom_data: None,
            }),
        }
        self.slots.push(Slot {
            characteristic: characteristic.into(),
            difficulty: difficulty.into(),
            doc,
            history: History::default(),
        });
        self.current = self.slots.len() - 1;
        Ok(())
    }

    pub fn remove_difficulty(
        &mut self,
        characteristic: &str,
        difficulty: &str,
    ) -> Result<(), String> {
        if self.slots.len() <= 1 {
            return Err("Cannot delete the last difficulty.".into());
        }
        let Some(index) = self
            .slots
            .iter()
            .position(|s| s.characteristic == characteristic && s.difficulty == difficulty)
        else {
            return Err("Difficulty not found.".into());
        };
        self.slots.remove(index);
        if self.current >= self.slots.len() {
            self.current = self.slots.len() - 1;
        } else if index < self.current {
            self.current -= 1;
        }
        if let Some(set) = self
            .info
            .sets
            .iter_mut()
            .find(|s| s.characteristic == characteristic)
        {
            set.difficulties.retain(|d| d.difficulty != difficulty);
        }
        self.info.sets.retain(|s| !s.difficulties.is_empty());
        Ok(())
    }

    pub fn filename(&self, slot: usize) -> String {
        let s = &self.slots[slot];
        self.info
            .find(&s.characteristic, &s.difficulty)
            .map(|d| d.filename.clone())
            .unwrap_or_else(|| format!("{}{}.dat", s.difficulty, s.characteristic))
    }

    /// The version a difficulty saves as.
    pub fn version(&self, slot: usize) -> MapVersion {
        match (self.format, self.slots[slot].doc.source_version) {
            (Format::V4, _) => MapVersion::V4,
            (Format::Legacy, MapVersion::V2) => MapVersion::V2,
            _ => MapVersion::V3,
        }
    }

    pub fn file(&self, name: &str) -> Option<&[u8]> {
        let want = normalize(name);
        self.files
            .iter()
            .find(|(n, _)| normalize(n) == want)
            .map(|(_, b)| b.as_slice())
    }

    pub fn set_file(&mut self, name: &str, bytes: Vec<u8>) {
        let want = normalize(name);
        match self.files.iter_mut().find(|(n, _)| normalize(n) == want) {
            Some(slot) => slot.1 = bytes,
            None => self.files.push((name.to_string(), bytes)),
        }
    }

    pub fn set_cover(&mut self, bytes: Vec<u8>) -> Result<String, String> {
        let name = if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            "cover.jpg"
        } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "cover.png"
        } else {
            return Err("A cover is a JPG or PNG image.".into());
        };
        self.drop_cover();
        self.files.retain(|(n, _)| normalize(n) != name);
        self.files.push((name.to_string(), bytes));
        self.replaced.retain(|n| n != name);
        self.info.cover_image_filename = name.to_string();
        Ok(name.to_string())
    }

    pub fn remove_cover(&mut self) {
        self.drop_cover();
        self.info.cover_image_filename.clear();
    }

    /// Out of the saved map, also when it comes in later (a map opened in part), unless Info.dat names it elsewhere.
    fn drop_cover(&mut self) {
        let old = normalize(&self.info.cover_image_filename);
        if old.is_empty() {
            return;
        }
        let mut rest = self.info.clone();
        rest.cover_image_filename.clear();
        let named = serde_json::to_string(&rest)
            .unwrap()
            .to_ascii_lowercase()
            .contains(&serde_json::to_string(&old).unwrap());
        if named {
            return;
        }
        self.files.retain(|(n, _)| normalize(n) != old);
        if !self.replaced.contains(&old) {
            self.replaced.push(old);
        }
    }
}
