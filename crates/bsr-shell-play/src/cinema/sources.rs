use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_trim;
use bsr_shell_core::sources::encode_component;
use url::Url;

/// Answers an H.264 MP4 without audio.
const PROXY: &str = "https://ytproxy.beatleader.pro/";
pub const RETRY_MS: f64 = 1500.0;
const QUALITIES: [&str; 3] = ["1080", "720", "480"];
const DEFAULT_QUALITY: &str = "720";
const LOCAL_EXTENSIONS: [&str; 3] = [".mp4", ".webm", ".vp9.mp4"];
const MEDIA_EXTENSIONS: [&str; 5] = ["mp4", "webm", "m4v", "mov", "ogv"];
const YOUTUBE_DOMAINS: [&str; 2] = ["youtube.com", "youtube-nocookie.com"];
const YOUTUBE_ID_PATHS: [&str; 4] = ["/embed/", "/shorts/", "/live/", "/v/"];
/// Theater's ReplaceIllegalFilesystemChars: Windows' invalid file name characters, and '.'.
const ILLEGAL_FILE_CHARS: &str = "<>:\"/\\|?*.";

pub fn file_safe(name: &str) -> String {
    name.chars()
        .map(|c| {
            if ILLEGAL_FILE_CHARS.contains(c) || (c as u32) < 0x20 {
                '_'
            } else {
                c
            }
        })
        .collect()
}

pub fn youtube_id(url: &str) -> Option<String> {
    let url = Url::parse(url).ok()?;
    let hostname = url.host_str().unwrap_or("");
    let host = hostname
        .strip_prefix("www.")
        .or_else(|| hostname.strip_prefix("m."))
        .unwrap_or(hostname);
    let non_empty = |id: &str| (!id.is_empty()).then(|| id.to_owned());
    if host == "youtu.be" {
        return non_empty(
            url.path()
                .get(1..)
                .unwrap_or("")
                .split('/')
                .next()
                .unwrap_or(""),
        );
    }
    let is_youtube = YOUTUBE_DOMAINS
        .iter()
        .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")));
    if !is_youtube {
        return None;
    }
    if let Some((_, id)) = url.query_pairs().find(|(key, _)| key == "v") {
        if !id.is_empty() {
            return Some(id.into_owned());
        }
    }
    YOUTUBE_ID_PATHS
        .iter()
        .find_map(|prefix| url.path().strip_prefix(prefix))
        .and_then(|rest| non_empty(rest.split('/').next().unwrap_or("")))
}

/// /^https?:\/\/[^?#]+\.(mp4|webm|m4v|mov|ogv)([?#].*)?$/i
pub fn is_media_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"))
    else {
        return false;
    };
    let (path, after_path) = rest.split_at(rest.find(['?', '#']).unwrap_or(rest.len()));
    // `.` matches no line terminator; `[^?#]` does.
    let ends_on_one_line = !after_path.contains(['\n', '\r', '\u{2028}', '\u{2029}']);
    ends_on_one_line
        && MEDIA_EXTENSIONS.iter().any(|extension| {
            path.len() > extension.len() + 1 && path.ends_with(&format!(".{extension}"))
        })
}

#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// The file names tried in order.
    Local(Vec<String>),
    Youtube {
        id: String,
        url: String,
    },
    File(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DebugParams {
    pub video: Option<String>,
    pub youtube_id: Option<String>,
    pub proxy: Option<String>,
}

pub fn sources_of(config: &Json, local: bool, quality: &Json) -> Vec<Source> {
    sources_with(config, local, quality, &DebugParams::default())
}

fn local_names(config: &Json) -> Vec<String> {
    let base = [config.get("title"), config.get("videoID")]
        .into_iter()
        .flatten()
        .find(|name| name.truthy())
        .map_or("video".to_owned(), Json::to_js_string);
    let video_file = config
        .get("videoFile")
        .filter(|file| file.truthy())
        .map(Json::to_js_string);
    video_file
        .into_iter()
        .chain(
            LOCAL_EXTENSIONS
                .iter()
                .map(|extension| file_safe(&base) + extension),
        )
        .collect()
}

pub fn sources_with(
    config: &Json,
    local: bool,
    quality: &Json,
    debug: &DebugParams,
) -> Vec<Source> {
    if let Some(video) = debug.video.as_ref().filter(|video| !video.is_empty()) {
        return vec![Source::File(video.clone())];
    }
    let mut sources = Vec::new();
    if local {
        sources.push(Source::Local(local_names(config)));
    }
    let video_url = config.get("videoUrl").and_then(Json::as_str);
    let id = config
        .get("videoID")
        .and_then(Json::as_str)
        .map(js_trim)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .or_else(|| video_url.and_then(youtube_id));
    let id = id.map(|id| {
        debug
            .youtube_id
            .clone()
            .filter(|debug_id| !debug_id.is_empty())
            .unwrap_or(id)
    });
    let quality = quality.to_js_string();
    let quality = if QUALITIES.contains(&quality.as_str()) {
        quality.as_str()
    } else {
        DEFAULT_QUALITY
    };
    let proxy = debug
        .proxy
        .as_deref()
        .filter(|proxy| !proxy.is_empty())
        .unwrap_or(PROXY);
    if let Some(id) = id {
        let url = format!("{proxy}{}?quality={quality}", encode_component(&id));
        sources.push(Source::Youtube { id, url });
    } else if let Some(url) = video_url.filter(|url| is_media_url(url)) {
        sources.push(Source::File(url.to_owned()));
    }
    sources
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(
            youtube_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=5").as_deref(),
            Some("dQw4w9WgXcQ")
        );
        assert_eq!(
            youtube_id("https://youtu.be/abc123?si=x").as_deref(),
            Some("abc123")
        );
        assert_eq!(
            youtube_id("https://m.youtube.com/shorts/xyz").as_deref(),
            Some("xyz")
        );
        assert_eq!(youtube_id("youtube.com/watch?v=x"), None);
        assert!(is_media_url("https://example.com/a/b.MP4?x=1"));
        assert!(!is_media_url("https://example.com/a.mp4x"));
        for (url, media) in [
            ("https://x.com/a.mp4?a\nb", false),
            ("https://x.com/a.mp4#t\u{2028}", false),
            ("https://x.com/a\n.mp4", true),
            ("https://x.com/a\u{2029}b.webm?x", true),
            ("https://x.com/a.mp4\n", false),
            ("https://x.com/a.mov?ok", true),
            ("HTTPS://X.COM/A.OGV#\r", false),
            ("https://x.com/a.m4v?\u{85}", true),
        ] {
            assert_eq!(is_media_url(url), media, "{url:?}");
        }
        assert_eq!(encode_component("a b/é"), "a%20b%2F%C3%A9");
        assert_eq!(file_safe("A: b.c?"), "A_ b_c_");
    }

    #[test]
    fn debug_sources() {
        let config = bsr_shell_core::json::parse(
            r#"{"videoID":"abc","videoUrl":"https://www.youtube.com/watch?v=abc"}"#,
        )
        .unwrap();
        let quality = Json::str("1080");
        let youtube = |url: &str| Source::Youtube {
            id: url
                .split('/')
                .next_back()
                .unwrap()
                .split('?')
                .next()
                .unwrap()
                .to_owned(),
            url: url.to_owned(),
        };
        let debug =
            |video: Option<&str>, youtube_id: Option<&str>, proxy: Option<&str>| DebugParams {
                video: video.map(str::to_owned),
                youtube_id: youtube_id.map(str::to_owned),
                proxy: proxy.map(str::to_owned),
            };
        assert_eq!(
            sources_of(&config, false, &quality),
            vec![youtube("https://ytproxy.beatleader.pro/abc?quality=1080")]
        );
        assert_eq!(
            sources_with(
                &config,
                true,
                &quality,
                &debug(Some("C:/v.mp4"), Some("zzz"), None)
            ),
            vec![Source::File("C:/v.mp4".into())]
        );
        assert_eq!(
            sources_with(&config, false, &quality, &debug(None, Some("zzz"), None)),
            vec![youtube("https://ytproxy.beatleader.pro/zzz?quality=1080")]
        );
        assert_eq!(
            sources_with(
                &config,
                false,
                &Json::Null,
                &debug(None, None, Some("http://localhost:3231/p/"))
            ),
            vec![youtube("http://localhost:3231/p/abc?quality=720")]
        );
        let file =
            bsr_shell_core::json::parse(r#"{"videoUrl":"https://example.com/v.mp4"}"#).unwrap();
        assert_eq!(
            sources_with(&file, false, &quality, &debug(None, Some("zzz"), None)),
            vec![Source::File("https://example.com/v.mp4".into())]
        );
    }
}
