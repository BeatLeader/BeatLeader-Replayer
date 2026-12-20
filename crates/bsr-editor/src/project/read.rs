use super::{Project, Slot};
use crate::audio::{song_length, SongLength};
use crate::doc::History;
use crate::load;
use crate::tempo::TempoMap;
use bsr_format::info::{DifficultyInfo, DifficultySet};
use bsr_format::zip::read_zip;
use bsr_format::{Beatmap, Info};
use serde::Deserialize;

/// A loaded v4 map's audio data file, written again as it was while the tempo and the song stay the same.
pub(super) struct LoadedAudio {
    pub(super) checksum: String,
    pub(super) bpm_data: String,
    pub(super) lufs_data: String,
    pub(super) length: SongLength,
    /// The song as this reader measures it at load: while it measures the same, `length` (the file's) stands.
    pub(super) measured: Option<SongLength>,
    pub(super) tempo: TempoMap,
}

#[derive(Deserialize)]
struct AudioFile {
    #[serde(rename = "songChecksum", default)]
    checksum: String,
    #[serde(rename = "songFrequency", default)]
    frequency: i32,
    #[serde(rename = "songSampleCount", default)]
    samples: i32,
    #[serde(rename = "bpmData")]
    bpm_data: Option<Box<serde_json::value::RawValue>>,
    #[serde(rename = "lufsData")]
    lufs_data: Option<Box<serde_json::value::RawValue>>,
}

/// JSON text without the whitespace between tokens; numbers stay as written.
fn compact(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    let (mut in_string, mut escaped) = (false, false);
    for c in json.chars() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
        } else if !c.is_ascii_whitespace() {
            in_string = c == '"';
            out.push(c);
        }
    }
    out
}

pub(super) fn normalize(name: &str) -> String {
    name.replace('\\', "/").to_ascii_lowercase()
}

pub(super) fn strip_common_folder(files: &mut [(String, Vec<u8>)]) {
    let Some(info) = files.iter().find(|(n, _)| {
        let n = normalize(n);
        n.ends_with("info.dat") && !n.ends_with("bpminfo.dat")
    }) else {
        return;
    };
    let path = info.0.replace('\\', "/");
    let Some(slash) = path.rfind('/') else {
        return;
    };
    let prefix = path[..=slash].to_string();
    for (name, _) in files.iter_mut() {
        let n = name.replace('\\', "/");
        if let Some(rest) = n.strip_prefix(&prefix) {
            *name = rest.to_string();
        }
    }
}

fn find(files: &[(String, Vec<u8>)], name: &str) -> Option<usize> {
    let want = normalize(name);
    files.iter().position(|(n, _)| normalize(n) == want)
}

pub(super) fn info_file(files: &[(String, Vec<u8>)]) -> Option<usize> {
    find(files, "Info.dat")
}

pub(super) struct ReadSlot {
    pub(super) slot: Slot,
    pub(super) warnings: Vec<String>,
    /// The names of the files its save writes anew.
    pub(super) replaced: Vec<String>,
}

fn missing(set: &DifficultySet, d: &DifficultyInfo) -> String {
    format!(
        "{} {}: {} is missing.",
        set.characteristic, d.difficulty, d.beatmap_filename
    )
}

/// A difficulty of the Info from `files`; Err: why it did not read.
pub(super) fn read_slot(
    info: &Info,
    set: &DifficultySet,
    d: &DifficultyInfo,
    files: &[(String, Vec<u8>)],
) -> Result<ReadSlot, String> {
    let Some(at) = find(files, &d.beatmap_filename) else {
        return Err(missing(set, d));
    };
    let lightshow = d
        .lightshow_filename
        .as_deref()
        .and_then(|n| find(files, n))
        .map(|i| files[i].1.as_slice());
    let audio = info
        .audio_data_filename
        .as_deref()
        .and_then(|n| find(files, n))
        .map(|i| files[i].1.as_slice());
    let map = Beatmap::parse(&files[at].1, lightshow, audio).map_err(|e| {
        format!(
            "{} {}: {} does not read ({e:?}).",
            set.characteristic, d.difficulty, d.beatmap_filename
        )
    })?;
    let mut replaced = vec![normalize(&d.beatmap_filename)];
    if let Some(name) = &d.lightshow_filename {
        replaced.push(normalize(name));
    }
    let loaded = load::difficulty(&map);
    Ok(ReadSlot {
        slot: Slot {
            characteristic: set.characteristic.clone(),
            difficulty: d.difficulty.clone(),
            doc: loaded.difficulty,
            history: History::default(),
        },
        warnings: loaded
            .warnings
            .into_iter()
            .map(|w| format!("{} {}: {w}", set.characteristic, d.difficulty))
            .collect(),
        replaced,
    })
}

pub(super) fn loaded_audio(
    info: &Info,
    files: &[(String, Vec<u8>)],
    tempo: TempoMap,
) -> Option<LoadedAudio> {
    let measured = find(files, &info.song_filename).and_then(|i| song_length(&files[i].1));
    info.audio_data_filename
        .as_deref()
        .and_then(|n| find(files, n))
        .and_then(|i| serde_json::from_slice::<AudioFile>(&files[i].1).ok())
        .filter(|a| a.frequency > 0 && a.samples > 0)
        .map(|a| LoadedAudio {
            checksum: a.checksum,
            bpm_data: a.bpm_data.map_or("[]".into(), |r| compact(r.get())),
            lufs_data: a.lufs_data.map_or("[]".into(), |r| compact(r.get())),
            length: SongLength {
                frequency: a.frequency,
                samples: a.samples,
            },
            measured,
            tempo,
        })
}

impl Project {
    pub fn add_zip(&mut self, bytes: &[u8]) -> Result<bool, String> {
        let entries = read_zip(bytes).map_err(|e| format!("{e:?}"))?;
        Ok(self.add_files(entries.into_iter().map(|e| (e.name, e.data)).collect()))
    }

    /// The rest of a map opened from part of it (the viewer's mirror holds the played difficulty alone): the
    /// difficulties missing so far read from these files, which join the map's own. A file the map has already stays
    /// as it is, and so do edits. True when a difficulty came in.
    pub fn add_files(&mut self, mut files: Vec<(String, Vec<u8>)>) -> bool {
        strip_common_folder(&mut files);
        for (name, bytes) in files {
            if find(&self.files, &name).is_none() {
                self.files.push((name, bytes));
            }
        }
        let Some(info) = info_file(&self.files).and_then(|i| Info::parse(&self.files[i].1).ok())
        else {
            return false;
        };
        let order = |characteristic: &str, difficulty: &str| {
            info.difficulty_sets
                .iter()
                .flat_map(|set| {
                    set.difficulties
                        .iter()
                        .map(move |d| (set.characteristic.as_str(), d.difficulty.as_str()))
                })
                .position(|(c, d)| c == characteristic && d == difficulty)
                .unwrap_or(usize::MAX)
        };
        let mut added = false;
        for set in &info.difficulty_sets {
            for d in &set.difficulties {
                let have = self.slots.iter().any(|s| {
                    s.characteristic == set.characteristic && s.difficulty == d.difficulty
                });
                if have || self.info.find(&set.characteristic, &d.difficulty).is_none() {
                    continue;
                }
                let Ok(read) = read_slot(&info, set, d, &self.files) else {
                    continue;
                };
                let rank = order(&set.characteristic, &d.difficulty);
                let at = self
                    .slots
                    .iter()
                    .position(|s| order(&s.characteristic, &s.difficulty) > rank)
                    .unwrap_or(self.slots.len());
                if at <= self.current {
                    self.current += 1;
                }
                self.slots.insert(at, read.slot);
                let gone = missing(set, d);
                self.warnings.retain(|w| *w != gone);
                self.warnings.extend(read.warnings);
                for name in read.replaced {
                    if !self.replaced.contains(&name) {
                        self.replaced.push(name);
                    }
                }
                added = true;
            }
        }
        let measured = self.file(&info.song_filename).and_then(song_length);
        match &mut self.audio {
            Some(audio) => {
                if audio.measured.is_none() {
                    audio.measured = measured;
                }
            }
            None => {
                let tempo = TempoMap::new(self.info.bpm, self.slots[0].doc.bpms.iter());
                self.audio = loaded_audio(&info, &self.files, tempo);
            }
        }
        added
    }

    /// A difficulty's files the map lacks, as BeatLeader's map mirror serves them: (name, path in the mirror's folder).
    pub fn mirror_files(&self, characteristic: &str, difficulty: &str) -> Vec<(String, String)> {
        let Some(info) = info_file(&self.files) else {
            return Vec::new();
        };
        bsr_format::mirror::info_files(&self.files[info].1, characteristic, difficulty)
            .unwrap_or_default()
            .into_iter()
            .filter(|f| find(&self.files, &f.name).is_none())
            .map(|f| (f.name, f.path))
            .collect()
    }
}
