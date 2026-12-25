//! The app's log file and version label. Every printed line (main.rs routes `println!` / `eprintln!` here) is also
//! appended to bsr-app.log in the per-user logs folder with its UTC time; stderr lines carry a "!".
//! The Windows release build is a GUI program: it attaches to a parent console when there is one.
//! A console or a pipe that takes no more output blocks a write for good, so a window's lines are printed on their own
//! thread (`print_aside`).

use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

static FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);
const LOG_NAME: &str = "bsr-app.log";
const OLD_LOG_NAME: &str = "bsr-app.old.log";
/// A log over this size at start is moved to OLD_LOG_NAME.
const ROTATE_AT: u64 = 4 << 20;
static PRINTER: OnceLock<Printer> = OnceLock::new();
/// Lines waiting to be printed; past them new ones reach only the log file.
const MAX_WAITING_LINES: usize = 10_000;
/// How long the exit waits for an output that takes nothing.
const FLUSH_STALL: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stream {
    Stdout,
    Stderr,
}

/// "0.1.0 test 1" (BSR_APP_RELEASE at build time), else "0.1.0 dev".
pub(crate) fn version() -> String {
    format!(
        "{} {}",
        env!("CARGO_PKG_VERSION"),
        option_env!("BSR_APP_RELEASE").unwrap_or("dev")
    )
}

fn path() -> Option<std::path::PathBuf> {
    crate::platform::user_dirs()
        .logs
        .map(|dir| dir.join(LOG_NAME))
}

/// Called first in main.
pub(crate) fn init() {
    crate::platform::attach_parent_console();
    if let Some(path) = path() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > ROTATE_AT) {
            let _ = std::fs::rename(&path, path.with_file_name(OLD_LOG_NAME));
        }
        if let Ok(file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            if let Ok(mut slot) = FILE.lock() {
                *slot = Some(file);
            }
        }
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    line(
        Stream::Stdout,
        format_args!(
            "{}",
            serde_json::json!({
                "event": "start",
                "version": version(),
                "os": std::env::consts::OS,
                "arch": std::env::consts::ARCH,
                "pid": std::process::id(),
                "exe": std::env::current_exe().map(|e| e.display().to_string()).unwrap_or_default(),
                "args": args,
                "log": path().map(|p| p.display().to_string()),
            })
        ),
    );
}

/// Write errors are ignored: a GUI program without a console has no stdout.
pub(crate) fn line(stream: Stream, args: std::fmt::Arguments<'_>) {
    let text = std::fmt::format(args);
    if let Ok(mut slot) = FILE.lock() {
        if let Some(file) = slot.as_mut() {
            let marker = if stream == Stream::Stderr { "! " } else { "" };
            let _ = writeln!(file, "{} {marker}{text}", utc_now());
        }
    }
    match PRINTER.get() {
        Some(printer) => printer.send(stream, text),
        None => print(stream, &text),
    }
}

fn print(stream: Stream, text: &str) {
    match stream {
        Stream::Stderr => {
            let _ = writeln!(std::io::stderr().lock(), "{text}");
        }
        Stream::Stdout => {
            let _ = writeln!(std::io::stdout().lock(), "{text}");
        }
    }
}

/// From here on the lines are printed on their own thread; `flush` before the process exits.
pub(crate) fn print_aside() {
    if let Some(printer) = Printer::start(MAX_WAITING_LINES, print) {
        let _ = PRINTER.set(printer);
    }
}

/// Waits for the lines still to be printed, as long as the output takes them.
pub(crate) fn flush() {
    if let Some(printer) = PRINTER.get() {
        printer.flush(FLUSH_STALL);
    }
}

struct Printer {
    lines: SyncSender<(Stream, String)>,
    sent: AtomicUsize,
    printed: Arc<AtomicUsize>,
}

impl Printer {
    /// None: no thread to be had.
    fn start(
        capacity: usize,
        mut print: impl FnMut(Stream, &str) + Send + 'static,
    ) -> Option<Self> {
        let (lines, waiting) = sync_channel::<(Stream, String)>(capacity);
        let printed = Arc::new(AtomicUsize::new(0));
        let count = printed.clone();
        std::thread::Builder::new()
            .name("log output".into())
            .spawn(move || {
                for (stream, text) in waiting {
                    print(stream, &text);
                    count.fetch_add(1, Ordering::Release);
                }
            })
            .ok()?;
        Some(Printer {
            lines,
            sent: AtomicUsize::new(0),
            printed,
        })
    }

    fn send(&self, stream: Stream, text: String) {
        self.sent.fetch_add(1, Ordering::Relaxed);
        if self.lines.try_send((stream, text)).is_err() {
            self.sent.fetch_sub(1, Ordering::Relaxed);
        }
    }

    /// Until every line is printed, or none was for `stall`.
    fn flush(&self, stall: Duration) {
        let mut printed = self.printed.load(Ordering::Acquire);
        let mut since = Instant::now();
        while printed < self.sent.load(Ordering::Relaxed) && since.elapsed() < stall {
            std::thread::sleep(Duration::from_millis(1));
            let now = self.printed.load(Ordering::Acquire);
            if now != printed {
                printed = now;
                since = Instant::now();
            }
        }
    }
}

/// 2026-11-21T23:50:01.123Z
fn utc_now() -> String {
    let since_epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let at = time::UtcDateTime::from_unix_timestamp(since_epoch.as_secs() as i64)
        .unwrap_or(time::UtcDateTime::UNIX_EPOCH);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        at.year(),
        u8::from(at.month()),
        at.day(),
        at.hour(),
        at.minute(),
        at.second(),
        since_epoch.subsec_millis()
    )
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use super::{Printer, Stream};

    #[test]
    fn a_blocked_output_holds_nobody_up() {
        let (release, blocked) = channel::<()>();
        let printer = Printer::start(4, move |_, _| {
            let _ = blocked.recv();
        })
        .unwrap();
        let started = Instant::now();
        for i in 0..1000 {
            printer.send(Stream::Stdout, i.to_string());
        }
        printer.flush(Duration::from_millis(50));
        assert!(started.elapsed() < Duration::from_secs(5));
        drop(release);
        printer.flush(Duration::from_secs(5));
        // One line in the blocked print, four waiting.
        let printed = printer.printed.load(std::sync::atomic::Ordering::Acquire);
        assert!((4..=5).contains(&printed), "{printed}");
    }

    #[test]
    fn flush_waits_for_a_slow_output() {
        let out = Arc::new(Mutex::new(Vec::new()));
        let printed = out.clone();
        let printer = Printer::start(100, move |stream, text| {
            std::thread::sleep(Duration::from_millis(5));
            printed
                .lock()
                .unwrap()
                .push((stream == Stream::Stderr, text.to_owned()));
        })
        .unwrap();
        for i in 0..20 {
            let stream = if i % 2 == 0 {
                Stream::Stdout
            } else {
                Stream::Stderr
            };
            printer.send(stream, i.to_string());
        }
        printer.flush(Duration::from_secs(5));
        let expected: Vec<_> = (0..20).map(|i| (i % 2 == 1, i.to_string())).collect();
        assert_eq!(*out.lock().unwrap(), expected);
    }

    #[test]
    fn version_label() {
        let version = super::version();
        assert!(version.starts_with(env!("CARGO_PKG_VERSION")));
        assert!(version.ends_with(option_env!("BSR_APP_RELEASE").unwrap_or("dev")));
    }

    #[test]
    fn utc_format() {
        let time = super::utc_now();
        assert_eq!(time.len(), 24, "{time}");
        assert!(time.starts_with("20") && time.ends_with('Z'), "{time}");
    }
}
