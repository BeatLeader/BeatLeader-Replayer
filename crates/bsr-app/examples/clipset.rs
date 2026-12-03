//! Linux X11: owns the CLIPBOARD selection with a text for a while, as another program's copy does.
//! Usage: clipset <text> <seconds>. Elsewhere it does nothing.

#[cfg(target_os = "linux")]
fn main() {
    use arboard::SetExtLinux;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let text = args.first().cloned().unwrap_or_default();
    let secs: u64 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(20);
    let mut clip = arboard::Clipboard::new().expect("the X11 clipboard");
    println!(
        "clipset pid {} owns CLIPBOARD for {secs} s: {text}",
        std::process::id()
    );
    let until = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    match clip.set().wait_until(until).text(text) {
        Ok(()) => println!("clipset done"),
        Err(e) => println!("clipset: {e}"),
    }
}

#[cfg(not(target_os = "linux"))]
fn main() {}
