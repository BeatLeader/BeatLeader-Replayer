pub(crate) fn open_url(url: &str) {
    if url.starts_with("https://") {
        xdg_open(url.as_ref());
    }
}

/// A file in its app, a folder in the file manager.
pub(crate) fn open_path(path: &std::path::Path) {
    xdg_open(path.as_os_str());
}

fn xdg_open(target: &std::ffi::OsStr) {
    match std::process::Command::new("xdg-open").arg(target).spawn() {
        Ok(mut child) => {
            let _ = std::thread::Builder::new()
                .name("xdg-open".into())
                .spawn(move || child.wait());
        }
        Err(e) => eprintln!("xdg-open: {e}"),
    }
}
