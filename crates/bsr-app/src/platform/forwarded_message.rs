use std::path::PathBuf;

use crate::integration::requests::Request;

pub(super) const MAX_MESSAGE: usize = 64 * 1024;

pub(super) fn decode(bytes: &[u8]) -> Result<Request, String> {
    if bytes.len() > MAX_MESSAGE {
        return Err(format!(
            "a message of {} bytes (over {MAX_MESSAGE})",
            bytes.len()
        ));
    }
    let message: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| format!("not JSON ({e})"))?;
    if message["v"].as_u64() != Some(1) {
        return Err("not version 1".into());
    }
    match message["kind"].as_str() {
        Some("url") => message["url"]
            .as_str()
            .filter(|u| !u.is_empty())
            .map(|u| Request::Url(u.to_owned()))
            .ok_or_else(|| "a url message without its url".into()),
        Some("files") => {
            let list = message["files"]
                .as_array()
                .ok_or("a files message without files")?;
            let mut files = Vec::new();
            for file in list {
                let path = PathBuf::from(file.as_str().ok_or("a file that is not a string")?);
                if !path.is_absolute() {
                    return Err(format!("{}: not an absolute path", path.display()));
                }
                files.push(path);
            }
            if files.is_empty() {
                return Err("no files".into());
            }
            Ok(Request::Files(files))
        }
        Some("activate") => Ok(Request::Activate),
        other => Err(format!("an unknown kind {other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::integration::requests::encode;

    #[test]
    fn messages_round_trip() {
        let abs = std::env::temp_dir().join("x.bsor");
        for r in [
            Request::Url("beatleader-replays://open?scoreId=1".into()),
            Request::Files(vec![abs.clone()]),
            Request::Activate,
        ] {
            let m = encode(&r, Some(Path::new("/tmp")));
            assert!(m.starts_with("{\"") && m.len() < 400, "{m}");
            assert_eq!(decode(m.as_bytes()), Ok(r));
        }
    }

    #[test]
    fn bad_messages() {
        let cases: &[(&str, &str)] = &[
            ("{", "not JSON"),
            (r#"{"v":2,"kind":"activate"}"#, "not version 1"),
            (r#"{"v":1,"kind":"run","cmd":"calc"}"#, "an unknown kind"),
            (r#"{"v":1,"kind":"url"}"#, "a url message without its url"),
            (
                r#"{"v":1,"kind":"files","files":["relative.bsor"]}"#,
                "relative.bsor: not an absolute path",
            ),
            (r#"{"v":1,"kind":"files","files":[]}"#, "no files"),
            (
                r#"{"v":1,"kind":"files","files":[1]}"#,
                "a file that is not a string",
            ),
        ];
        for (m, want) in cases {
            let got = decode(m.as_bytes()).unwrap_err();
            assert!(got.starts_with(want), "{m}: {got}");
        }
        let big = format!(
            r#"{{"v":1,"kind":"url","url":"{}"}}"#,
            "a".repeat(MAX_MESSAGE)
        );
        assert!(decode(big.as_bytes()).unwrap_err().contains("over 65536"));
    }
}
