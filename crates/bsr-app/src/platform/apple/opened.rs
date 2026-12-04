use std::path::PathBuf;
use std::sync::Mutex;

/// Taken as dropped files.
static FILES: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
/// The app's own links.
static LINKS: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub(in crate::platform) fn push_files(paths: impl IntoIterator<Item = PathBuf>) {
    if let Ok(mut files) = FILES.lock() {
        files.extend(paths);
    }
}

pub(in crate::platform) fn push_link(link: String) {
    if let Ok(mut links) = LINKS.lock() {
        links.push(link);
    }
}

pub(crate) fn take_opened_files() -> Vec<PathBuf> {
    FILES
        .lock()
        .map(|mut files| std::mem::take(&mut *files))
        .unwrap_or_default()
}

pub(crate) fn take_opened_urls() -> Vec<String> {
    LINKS
        .lock()
        .map(|mut links| std::mem::take(&mut *links))
        .unwrap_or_default()
}
