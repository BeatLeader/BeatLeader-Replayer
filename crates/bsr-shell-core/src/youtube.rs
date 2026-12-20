use crate::web_url::WebUrl;

const YOUTUBE_DOMAINS: [&str; 2] = ["youtube.com", "youtube-nocookie.com"];
const YOUTUBE_ID_PATHS: [&str; 4] = ["/embed/", "/shorts/", "/live/", "/v/"];

pub fn youtube_id(url: &str) -> Option<String> {
    let url = WebUrl::parse(url)?;
    let hostname = url.host().unwrap_or_default();
    let host = hostname
        .strip_prefix("www.")
        .or_else(|| hostname.strip_prefix("m."))
        .unwrap_or(&hostname);
    let path = url.path();
    let non_empty = |id: &str| (!id.is_empty()).then(|| id.to_owned());
    if host == "youtu.be" {
        return non_empty(path.get(1..).unwrap_or("").split('/').next().unwrap_or(""));
    }
    let is_youtube = YOUTUBE_DOMAINS
        .iter()
        .any(|domain| host == *domain || host.ends_with(&format!(".{domain}")));
    if !is_youtube {
        return None;
    }
    if let Some(id) = url.search_params().get("v") {
        if !id.is_empty() {
            return Some(id.to_owned());
        }
    }
    YOUTUBE_ID_PATHS
        .iter()
        .find_map(|prefix| path.strip_prefix(prefix))
        .and_then(|rest| non_empty(rest.split('/').next().unwrap_or("")))
}

fn is_video_id(text: &str) -> bool {
    text.len() == 11
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// From a link (YouTube, YouTube Music, youtu.be, with or without the scheme) or the id itself.
pub fn video_id(text: &str) -> Option<String> {
    let text = text.trim();
    if is_video_id(text) {
        return Some(text.to_owned());
    }
    youtube_id(text)
        .or_else(|| {
            (!text.contains("://"))
                .then(|| youtube_id(&format!("https://{text}")))
                .flatten()
        })
        .filter(|id| is_video_id(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_from_urls() {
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
    }

    #[test]
    fn video_ids_from_links() {
        let id = Some("dQw4w9WgXcQ".to_owned());
        for text in [
            "dQw4w9WgXcQ",
            " https://www.youtube.com/watch?v=dQw4w9WgXcQ&list=RD ",
            "https://music.youtube.com/watch?v=dQw4w9WgXcQ&si=abc",
            "https://youtu.be/dQw4w9WgXcQ?t=42",
            "youtu.be/dQw4w9WgXcQ",
            "www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://m.youtube.com/shorts/dQw4w9WgXcQ",
            "https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ",
        ] {
            assert_eq!(video_id(text), id, "{text}");
        }
        for text in [
            "",
            "3f2a1",
            "dQw4w9WgXc",
            "https://www.youtube.com/watch?v=dQw4w9WgXcQQ",
            "https://example.com/watch?v=dQw4w9WgXcQ",
            "https://www.youtube.com/@RickAstleyYT",
            "dQw4w9WgXc!",
        ] {
            assert_eq!(video_id(text), None, "{text}");
        }
    }
}
