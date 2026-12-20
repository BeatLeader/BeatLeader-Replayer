use super::read::normalize;
use super::{Format, Project};
use crate::audio::{song_length, SongLength};
use crate::save;
use crate::songcore;
use crate::tempo::TempoMap;
use bsr_format::zip::stored_zip;
use bsr_format::MapVersion;

impl Project {
    fn legacy_file(&mut self, slot: usize) -> (String, Vec<u8>, Vec<String>) {
        let name = self.filename(slot);
        let doc = &mut self.slots[slot].doc;
        let (text, warnings) = if doc.source_version == MapVersion::V2 {
            save::difficulty_v2(doc)
        } else {
            save::difficulty_v3_with_warnings(doc)
        };
        (name, text.into_bytes(), warnings)
    }

    fn lightshow_name(&self, characteristic: &str, difficulty: &str) -> String {
        self.info
            .find(characteristic, difficulty)
            .and_then(|d| d.lightshow_filename.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("{difficulty}{characteristic}.lightshow.dat"))
    }

    fn song_length(&self, warnings: &mut Vec<String>) -> SongLength {
        let measured = self.file(&self.info.song_filename).and_then(song_length);
        if let Some(audio) = self
            .audio
            .as_ref()
            .filter(|a| measured.is_none() || a.measured == measured)
        {
            return audio.length;
        }
        if let Some(length) = measured {
            return length;
        }
        warnings.push(format!(
            "{} is not Ogg Vorbis or WAV: the audio data file guesses the song's length.",
            self.info.song_filename
        ));
        let tempo = self.tempo();
        let last = self
            .slots
            .iter()
            .flat_map(|s| {
                s.doc
                    .notes
                    .iter()
                    .map(|n| n.b)
                    .chain(s.doc.walls.iter().map(|w| w.b + w.d))
            })
            .fold(0.0, f64::max);
        SongLength {
            frequency: 44100,
            samples: ((tempo.time(last) + 5.0) * 44100.0) as i32,
        }
    }

    /// The audio data file (name, text): the current difficulty's tempo in samples of the song.
    fn audio_file(&self, warnings: &mut Vec<String>) -> (String, Vec<u8>, f64) {
        let length = self.song_length(warnings);
        let tempo = self.tempo();
        let others = self
            .slots
            .iter()
            .any(|s| TempoMap::new(self.info.bpm, s.doc.bpms.iter()) != tempo);
        if others {
            warnings.push(format!(
                "v4 difficulties share one tempo: {} {}'s BPM changes are saved.",
                self.slots[self.current].characteristic, self.slots[self.current].difficulty
            ));
        }
        let (checksum, bpm_data, lufs_data) = match &self.audio {
            Some(a) if a.tempo == tempo && a.length == length => (
                a.checksum.as_str(),
                a.bpm_data.clone(),
                a.lufs_data.as_str(),
            ),
            Some(a) => (
                a.checksum.as_str(),
                save::bpm_data_v4(&tempo, length),
                a.lufs_data.as_str(),
            ),
            None => ("", save::bpm_data_v4(&tempo, length), "[]"),
        };
        let name = self
            .info
            .audio_data_filename
            .clone()
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "AudioData.dat".into());
        let text = save::audio_v4(length, checksum, &bpm_data, lufs_data);
        (
            name,
            text.into_bytes(),
            length.samples as f64 / length.frequency as f64,
        )
    }

    fn info_v4(
        &self,
        duration: f64,
        audio: &str,
        lightshows: &[(usize, String)],
    ) -> (Vec<u8>, Vec<String>) {
        let lightshow = |c: &str, d: &str| -> String {
            self.slots
                .iter()
                .position(|s| s.characteristic == c && s.difficulty == d)
                .and_then(|i| lightshows.iter().find(|(s, _)| *s == i))
                .map_or_else(|| self.lightshow_name(c, d), |(_, n)| n.clone())
        };
        let mut warnings = Vec::new();
        let converted;
        let info = if self.info_v2 {
            converted = songcore::to_schemes(&self.info, &self.environments, &mut warnings);
            &converted
        } else {
            &self.info
        };
        let (text, w) = save::info_v4(
            info,
            &save::V4Names {
                audio_data: audio,
                song_duration: duration,
                lightshow: &lightshow,
            },
        );
        warnings.extend(w);
        (text.into_bytes(), warnings)
    }

    fn mod_data_warning(&self, warnings: &mut Vec<String>) {
        let modded = self.slots.iter().any(|s| {
            s.doc.source_version != MapVersion::V4
                && (!s.doc.meta.custom_events.is_empty()
                    || !s.doc.meta.custom_data.is_empty()
                    || s.doc.notes.iter().any(|n| n.custom_data.is_some())
                    || s.doc.walls.iter().any(|n| n.custom_data.is_some())
                    || s.doc.events.iter().any(|n| n.custom_data.is_some()))
        });
        if modded {
            warnings.push(
                "Mods (Chroma, Noodle Extensions) don't read v4 maps: their customData is kept but does nothing in the game.".into(),
            );
        }
    }

    /// Info.dat, the audio data file (v4), every difficulty's files.
    pub fn map_files(&mut self) -> (Vec<(String, Vec<u8>)>, Vec<String>) {
        let mut warnings = Vec::new();
        if self.format == Format::Legacy {
            let mut out = vec![(
                "Info.dat".to_string(),
                save::info_v2(&self.info).into_bytes(),
            )];
            for i in 0..self.slots.len() {
                let (name, bytes, w) = self.legacy_file(i);
                warnings.extend(w);
                out.push((name, bytes));
            }
            return (out, warnings);
        }
        self.mod_data_warning(&mut warnings);
        let (audio_name, audio, duration) = self.audio_file(&mut warnings);
        let mut out = vec![(audio_name.clone(), audio)];
        let mut lightshows: Vec<(usize, String)> = Vec::new();
        let mut written: Vec<(String, String)> = Vec::new();
        for i in 0..self.slots.len() {
            let name = self.filename(i);
            let files = save::difficulty_v4(&mut self.slots[i].doc);
            warnings.extend(files.warnings);
            out.push((name, files.beatmap.into_bytes()));
            let (c, d) = (&self.slots[i].characteristic, &self.slots[i].difficulty);
            let want = self.lightshow_name(c, d);
            let taken = |n: &str, written: &[(String, String)]| {
                written.iter().any(|(w, _)| w.eq_ignore_ascii_case(n))
            };
            let name = match written.iter().find(|(_, text)| *text == files.lightshow) {
                Some((n, _)) => n.clone(),
                None if !taken(&want, &written) => want,
                None => {
                    let mut n = format!("{d}{c}.lightshow.dat");
                    let mut k = 2;
                    while taken(&n, &written) {
                        n = format!("{d}{c}{k}.lightshow.dat");
                        k += 1;
                    }
                    n
                }
            };
            if !taken(&name, &written) {
                written.push((name.clone(), files.lightshow.clone()));
                out.push((name.clone(), files.lightshow.into_bytes()));
            }
            lightshows.push((i, name));
        }
        let (info, w) = self.info_v4(duration, &audio_name, &lightshows);
        warnings.extend(w);
        out.insert(0, ("Info.dat".to_string(), info));
        (out, warnings)
    }

    /// What the preview reads: Info.dat and the current difficulty's files.
    pub fn preview_files(&mut self) -> Vec<(String, Vec<u8>)> {
        let slot = self.current;
        if self.format == Format::Legacy {
            let (name, bytes, _) = self.legacy_file(slot);
            return vec![
                (
                    "Info.dat".to_string(),
                    save::info_v2(&self.info).into_bytes(),
                ),
                (name, bytes),
            ];
        }
        let mut warnings = Vec::new();
        let (audio_name, audio, duration) = self.audio_file(&mut warnings);
        let files = save::difficulty_v4(&mut self.slots[slot].doc);
        let lightshow = self.lightshow_name(
            &self.slots[slot].characteristic,
            &self.slots[slot].difficulty,
        );
        let (info, _) = self.info_v4(duration, &audio_name, &[(slot, lightshow.clone())]);
        vec![
            ("Info.dat".to_string(), info),
            (audio_name, audio),
            (self.filename(slot), files.beatmap.into_bytes()),
            (lightshow, files.lightshow.into_bytes()),
        ]
    }

    /// Every file of the map: its own files, then the ones it keeps as they are (song, cover, extras).
    pub fn export(&mut self) -> (Vec<(String, Vec<u8>)>, Vec<String>) {
        let (mut out, warnings) = self.map_files();
        let written: Vec<String> = out.iter().map(|(n, _)| normalize(n)).collect();
        for (name, bytes) in &self.files {
            let n = normalize(name);
            if !self.replaced.contains(&n) && !written.contains(&n) {
                out.push((name.clone(), bytes.clone()));
            }
        }
        (out, warnings)
    }

    pub fn export_zip(&mut self) -> (Vec<u8>, Vec<String>) {
        let (files, warnings) = self.export();
        let zip = stored_zip(files.iter().map(|(n, b)| (n.as_str(), b.as_slice())));
        (zip, warnings)
    }
}
