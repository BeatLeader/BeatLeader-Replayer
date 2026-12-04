//! The app's log file and version label. Every printed line (main.rs routes `println!` / `eprintln!` here) is also
//! appended to bsr-app.log in the per-user logs folder with its UTC time; stderr lines carry a "!".
//! The Windows release build is a GUI program: it attaches to a parent console when there is one.

use std::io::Write;
use std::sync::Mutex;

static FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);
const LOG_NAME: &str = "bsr-app.log";
const OLD_LOG_NAME: &str = "bsr-app.old.log";
/// A log over this size at start is moved to OLD_LOG_NAME.
const ROTATE_AT: u64 = 4 << 20;
const SECONDS_PER_DAY: i64 = 86400;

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
    match stream {
        Stream::Stderr => {
            let _ = writeln!(std::io::stderr().lock(), "{text}");
        }
        Stream::Stdout => {
            let _ = writeln!(std::io::stdout().lock(), "{text}");
        }
    }
    if let Ok(mut slot) = FILE.lock() {
        if let Some(file) = slot.as_mut() {
            let marker = if stream == Stream::Stderr { "! " } else { "" };
            let _ = writeln!(file, "{} {marker}{text}", utc_now());
        }
    }
}

/// (year, month, day) of a day count since 1970-01-01: H. Hinnant's civil_from_days.
pub(crate) fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

/// 2026-11-21T23:50:01.123Z
fn utc_now() -> String {
    let since_epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let seconds = since_epoch.as_secs() as i64;
    let (days, of_day) = (
        seconds.div_euclid(SECONDS_PER_DAY),
        seconds.rem_euclid(SECONDS_PER_DAY),
    );
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        of_day / 3600,
        of_day / 60 % 60,
        of_day % 60,
        since_epoch.subsec_millis()
    )
}

#[cfg(test)]
mod tests {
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
