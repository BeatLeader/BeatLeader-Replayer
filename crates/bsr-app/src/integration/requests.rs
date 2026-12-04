//! What a launch asks of the app (a link, files, or just its window), as the command line gives it and as it is
//! forwarded to the running instance.

use std::path::{Path, PathBuf};

/// The log keeps this many characters of a link.
const LOGGED_LINK_CHARS: usize = 300;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Request {
    Url(String),
    /// Absolute paths, opened together.
    Files(Vec<PathBuf>),
    Activate,
}

impl Request {
    /// The forwarded message's `kind`.
    pub(crate) fn kind(&self) -> &'static str {
        match self {
            Request::Url(_) => "url",
            Request::Files(_) => "files",
            Request::Activate => "activate",
        }
    }
}

/// `{"v":1,"kind":"url"|"files"|"activate","url":..,"files":[..],"cwd":..}`
pub(crate) fn encode(request: &Request, cwd: Option<&Path>) -> String {
    let mut message = serde_json::json!({"v": 1});
    message["kind"] = request.kind().into();
    match request {
        Request::Url(url) => message["url"] = url.as_str().into(),
        Request::Files(files) => {
            message["files"] = files
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .into();
        }
        Request::Activate => {}
    }
    if let Some(cwd) = cwd {
        message["cwd"] = cwd.display().to_string().into();
    }
    message.to_string()
}

/// An existing local file or folder, made absolute; file:// URIs too (Linux's %U).
pub(crate) fn local_path(argument: &str) -> Option<PathBuf> {
    let path = match argument.strip_prefix("file://") {
        Some(rest) => {
            let path = rest.strip_prefix("localhost").unwrap_or(rest);
            PathBuf::from(
                percent_encoding::percent_decode_str(path)
                    .decode_utf8_lossy()
                    .into_owned(),
            )
        }
        None => PathBuf::from(argument),
    };
    if !path.exists() {
        return None;
    }
    std::path::absolute(&path).ok()
}

/// The link's first characters, for the log.
pub(crate) fn link_for_log(link: &str) -> String {
    let mut shortened: String = link.chars().take(LOGGED_LINK_CHARS).collect();
    if shortened.len() < link.len() {
        shortened.push('…');
    }
    shortened
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_and_links() {
        assert_eq!(
            percent_encoding::percent_decode_str("/home/a%20b/x%2Ebsor%").decode_utf8_lossy(),
            "/home/a b/x.bsor%"
        );
        assert_eq!(local_path("this-file-does-not-exist.bsor"), None);
        let here = std::env::current_dir().unwrap();
        assert_eq!(local_path("."), std::path::absolute(&here).ok());
        assert_eq!(link_for_log(&"x".repeat(400)).chars().count(), 301);
    }
}
