use super::http::Method;

const API_HOST: &str = "api.beatleader.com";
/// The live streams' server: a chat emote's upload (PROTOCOL 2.7).
const SOCKETS_HOST: &str = "sockets.api.beatleader.com";

/// Whether BeatLeader takes the login's access token on this call: only these endpoints ever see it.
pub(crate) fn takes_bearer(method: Method, url: &str) -> bool {
    let Ok(url) = url::Url::parse(url) else {
        return false;
    };
    let host = url.host_str();
    if url.scheme() != "https"
        || !(host == Some(API_HOST) || host == Some(SOCKETS_HOST))
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return false;
    }
    let segments: Vec<&str> = url
        .path_segments()
        .map(|s| s.filter(|part| !part.is_empty()).collect())
        .unwrap_or_default();
    use Method::{Delete, Get, Patch, Post, Put};
    if host == Some(SOCKETS_HOST) {
        return matches!(
            (method, segments.as_slice()),
            (Post, ["stream", "emotes", _])
        );
    }
    matches!(
        (method, segments.as_slice()),
        (Get | Patch, ["user"])
            | (Get, ["user", "id" | "hsvconfigs"])
            | (Get | Put | Delete, ["user", "reesabers"])
            | (Get | Post, ["hsvconfig"])
            | (Get | Put | Delete, ["hsvconfig", _])
            | (Get, ["score", "random"])
            | (Get, ["watched", _])
            | (Get, ["otherreplays", _])
            | (_, ["v2", "user", "playlists", ..])
            | (_, ["v2", "playlist", ..])
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use Method::{Delete, Get, Patch, Post, Put};

    #[test]
    fn only_the_login_endpoints() {
        let api = "https://api.beatleader.com";
        for (method, path) in [
            (Get, "/user"),
            (Get, "/user/id"),
            (Patch, "/user?leftSaberColor=%23ff0000"),
            (Get, "/user/hsvconfigs"),
            (Get, "/hsvconfig/12"),
            (Post, "/hsvconfig"),
            (Put, "/hsvconfig/12"),
            (Delete, "/hsvconfig/12"),
            (Get, "/score/random?scoreSource=friends"),
            (Get, "/watched/123"),
            (Get, "/user/reesabers"),
            (Put, "/user/reesabers"),
            (Delete, "/user/reesabers"),
            (Get, "/v2/user/playlists"),
            (Get, "/v2/playlist/42"),
            (Post, "/v2/playlist?type=replays"),
            (Put, "/v2/playlist/42/items/7"),
            (Delete, "/v2/playlist/42/items/7"),
            (Get, "/otherreplays/abc.bsortemp"),
        ] {
            assert!(
                takes_bearer(method, &format!("{api}{path}")),
                "{method:?} {path}"
            );
        }
        assert!(takes_bearer(
            Post,
            "https://sockets.api.beatleader.com/stream/emotes/1001?code=blHype"
        ));
        assert!(takes_bearer(
            Post,
            "https://sockets.api.beatleader.com/stream/emotes/global?code=a_b"
        ));
        for (method, url) in [
            (
                Get,
                "https://api.beatleader.com/score/123?fallbackToRedirect=true",
            ),
            (Get, "https://api.beatleader.com/player/76561198000000000"),
            (Delete, "https://api.beatleader.com/user"),
            (Post, "https://api.beatleader.com/oauth2/token"),
            (Get, "https://api.beatleader.xyz/user"),
            (Get, "http://api.beatleader.com/user"),
            (Get, "https://api.beatleader.com:8443/user"),
            (Get, "https://x@api.beatleader.com/user"),
            (Get, "https://api.beatleader.com.evil.example/user"),
            (
                Get,
                "https://cdn.otherreplays.beatleader.com/otherreplays/a.bsortemp",
            ),
            (Get, "https://api.beatleader.com/v2/playlists"),
            (Get, "https://sockets.api.beatleader.com/stream/emotes/1001"),
            (Post, "https://sockets.api.beatleader.com/user"),
            (
                Post,
                "http://127.0.0.1:5481/stream/emotes/1001?code=x&as=2001",
            ),
            (Post, "https://api.beatleader.com/stream/emotes/1001"),
            (Get, "not a url"),
        ] {
            assert!(!takes_bearer(method, url), "{method:?} {url}");
        }
    }
}
