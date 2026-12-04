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

/// A file `read` doesn't find is skipped, as the page skips it.
pub fn level_hash(
    info_bytes: &[u8],
    read: &mut dyn FnMut(&str) -> Option<Vec<u8>>,
) -> Option<String> {
    let text = String::from_utf8_lossy(info_bytes);
    let info = json::parse(text.trim_start_matches('\u{feff}')).ok()?;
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
