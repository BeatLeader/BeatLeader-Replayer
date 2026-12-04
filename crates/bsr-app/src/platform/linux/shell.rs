pub(crate) fn open_url(url: &str) {
    if !url.starts_with("https://") {
        return;
    }
    match std::process::Command::new("xdg-open").arg(url).spawn() {
        Ok(mut child) => {
            let _ = std::thread::Builder::new()
                .name("xdg-open".into())
                .spawn(move || child.wait());
        }
        Err(e) => eprintln!("xdg-open: {e}"),
    }
}
