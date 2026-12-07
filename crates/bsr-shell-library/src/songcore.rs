use bsr_shell_core::json::{self, Json};
use sha1::{Digest, Sha1};

fn non_empty_text(value: Option<&Json>) -> Option<String> {
    value
        .and_then(Json::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

/// SongCore's hashed files after Info.dat, in its order.
fn hash_input_files(info: &Json) -> Vec<String> {
    let mut files = Vec::new();
    let is_v4 = info
        .get("version")
        .and_then(Json::as_str)
        .is_some_and(|version| version.starts_with('4'));
    if is_v4 {
        files.extend(non_empty_text(
            info.get("audio")
                .and_then(|audio| audio.get("audioDataFilename")),
        ));
        for difficulty in info
            .get("difficultyBeatmaps")
            .and_then(Json::as_array)
            .unwrap_or(&[])
        {
            files.extend(non_empty_text(difficulty.get("beatmapDataFilename")));
            files.extend(non_empty_text(difficulty.get("lightshowDataFilename")));
        }
        return files;
    }
    for set in info
        .get("_difficultyBeatmapSets")
        .and_then(Json::as_array)
        .unwrap_or(&[])
    {
        for difficulty in set
            .get("_difficultyBeatmaps")
            .and_then(Json::as_array)
            .unwrap_or(&[])
        {
            files.extend(non_empty_text(difficulty.get("_beatmapFilename")));
        }
    }
    files
}

fn parse_info(info_bytes: &[u8]) -> Option<Json> {
    let text = String::from_utf8_lossy(info_bytes);
    json::parse(text.trim_start_matches('\u{feff}')).ok()
}

/// The files [`level_hash`] reads after Info.dat, in its order; None when the bytes are no JSON.
pub fn hash_inputs(info_bytes: &[u8]) -> Option<Vec<String>> {
    parse_info(info_bytes).map(|info| hash_input_files(&info))
}

/// A file `read` doesn't find is skipped, as the page skips it.
pub fn level_hash(
    info_bytes: &[u8],
    read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
) -> Option<String> {
    let info = parse_info(info_bytes)?;
    let mut hasher = Sha1::new();
    hasher.update(info_bytes);
    for name in hash_input_files(&info) {
        if let Some(bytes) = read(&name) {
            hasher.update(&bytes);
        }
    }
    Some(hex::encode(hasher.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashed_files_in_order() {
        let v2 = br#"{"_difficultyBeatmapSets":[{"_difficultyBeatmaps":[{"_beatmapFilename":"Hard.dat"},{"_beatmapFilename":""}]},{"_difficultyBeatmaps":[{"_beatmapFilename":"Lawless.dat"}]}]}"#;
        assert_eq!(
            hash_inputs(v2),
            Some(vec!["Hard.dat".to_owned(), "Lawless.dat".to_owned()])
        );
        let v4 = "\u{feff}{\"version\":\"4.0.1\",\"audio\":{\"audioDataFilename\":\"a.dat\"},\"difficultyBeatmaps\":[{\"beatmapDataFilename\":\"e.dat\",\"lightshowDataFilename\":\"l.dat\"}]}";
        assert_eq!(
            hash_inputs(v4.as_bytes()),
            Some(vec![
                "a.dat".to_owned(),
                "e.dat".to_owned(),
                "l.dat".to_owned()
            ])
        );
        assert_eq!(hash_inputs(b"not json"), None);
        let mut read = |name: &str| (name == "Hard.dat").then(|| b"x".to_vec());
        assert_eq!(
            level_hash(v2, &mut read),
            Some(sha1_hex(&[v2.as_slice(), b"x"]))
        );
    }

    fn sha1_hex(parts: &[&[u8]]) -> String {
        let mut hasher = Sha1::new();
        for part in parts {
            hasher.update(part);
        }
        hex::encode(hasher.finalize())
    }

    #[test]
    fn fips_vectors() {
        assert_eq!(sha1_hex(&[b""]), "da39a3ee5e6b4b0d3255bfef95601890afd80709");
        assert_eq!(
            sha1_hex(&[b"abc"]),
            "a9993e364706816aba3e25717850c26c9cd0d89d"
        );
        assert_eq!(
            sha1_hex(&[b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"]),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
        assert_eq!(
            sha1_hex(&[
                b"abcdbcdecdefdefgefgh",
                b"fghighijhijkijkljklmklmnlmnomnopnopq"
            ]),
            "84983e441c3bd26ebaae4aa1f95129e5e54670f1"
        );
        let million = vec![b'a'; 1_000_000];
        assert_eq!(
            sha1_hex(&[&million]),
            "34aa973cd4c4daa4f61eeb2bdbad27316534016f"
        );
    }
}
