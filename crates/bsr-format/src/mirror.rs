//! BeatLeader's map folder mirror: where it keeps the files a played difficulty needs.

use crate::package::{MapFiles, NeededFiles};
use crate::zip::ZipEntry;

/// The characteristic and difficulty names in the mirror's casing.
const CHARACTERISTICS: [&str; 8] = [
    "Standard",
    "OneSaber",
    "NoArrows",
    "90Degree",
    "360Degree",
    "Lightshow",
    "Lawless",
    "Legacy",
];
const DIFFICULTIES: [&str; 5] = ["Easy", "Normal", "Hard", "Expert", "ExpertPlus"];

/// A file as the info names it and its path in the map's folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MirrorFile {
    pub name: String,
    pub path: String,
}

fn mirror_name(names: &[&str], name: &str) -> String {
    names
        .iter()
        .find(|n| n.eq_ignore_ascii_case(name))
        .map_or_else(|| name.to_owned(), |n| (*n).to_owned())
}

/// The beatmap at `<Characteristic>/<Difficulty>.dat`, a v4 lightshow at `<Characteristic>/<Difficulty>.lightshow.dat`,
/// the v4 audio data at `audiodata.dat`.
pub fn files(needed: &NeededFiles) -> Vec<MirrorFile> {
    let base = format!(
        "{}/{}",
        mirror_name(&CHARACTERISTICS, &needed.characteristic),
        mirror_name(&DIFFICULTIES, &needed.difficulty)
    );
    let file = |name: &str, path: String| MirrorFile {
        name: name.to_owned(),
        path,
    };
    let mut out = vec![file(&needed.beatmap, format!("{base}.dat"))];
    if let Some(lightshow) = &needed.lightshow {
        out.push(file(lightshow, format!("{base}.lightshow.dat")));
    }
    if let Some(audio_data) = &needed.audio_data {
        out.push(file(audio_data, "audiodata.dat".to_owned()));
    }
    out
}

/// [`files`] for a map folder's info.dat; None when the bytes are no info or the difficulty isn't in it.
pub fn info_files(info: &[u8], characteristic: &str, difficulty: &str) -> Option<Vec<MirrorFile>> {
    let mut map = MapFiles::new();
    map.insert(ZipEntry {
        name: "Info.dat".into(),
        data: info.to_vec(),
        crc_ok: true,
    });
    let needed = map.needed_files(characteristic, difficulty)?.ok()?;
    Some(files(&needed))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(files: &[MirrorFile]) -> Vec<(&str, &str)> {
        files
            .iter()
            .map(|f| (f.name.as_str(), f.path.as_str()))
            .collect()
    }

    #[test]
    fn mirror_paths() {
        let v4 = br#"{"version":"4.0.1","song":{"title":"x"},"audio":{"songFilename":"song.ogg","audioDataFilename":"BPMInfo.dat"},
            "difficultyBeatmaps":[{"characteristic":"standard","difficulty":"expertplus","beatmapDataFilename":"ExpertPlus.dat",
            "lightshowDataFilename":"Lights.dat"},{"characteristic":"OneSaber","difficulty":"Hard","beatmapDataFilename":"One.dat",
            "lightshowDataFilename":""}]}"#;
        let files = info_files(v4, "Standard", "ExpertPlus").unwrap();
        assert_eq!(
            paths(&files),
            [
                ("ExpertPlus.dat", "Standard/ExpertPlus.dat"),
                ("Lights.dat", "Standard/ExpertPlus.lightshow.dat"),
                ("BPMInfo.dat", "audiodata.dat")
            ]
        );
        let files = info_files(v4, "OneSaber", "Hard").unwrap();
        assert_eq!(
            paths(&files),
            [
                ("One.dat", "OneSaber/Hard.dat"),
                ("BPMInfo.dat", "audiodata.dat")
            ]
        );
        assert_eq!(info_files(v4, "Standard", "Easy"), None);
        assert_eq!(info_files(b"not json", "Standard", "Easy"), None);
        let v2 = br#"{"_version":"2.0.0","_songFilename":"song.egg","_difficultyBeatmapSets":[{"_beatmapCharacteristicName":"Standard",
            "_difficultyBeatmaps":[{"_difficulty":"Expert","_beatmapFilename":"Expert.dat"}]}]}"#;
        let files = info_files(v2, "VerticalStandard", "Expert").unwrap();
        assert_eq!(paths(&files), [("Expert.dat", "Standard/Expert.dat")]);
    }
}
