//! The app's log file and version label. Every printed line (main.rs routes `println!` / `eprintln!` here) is also
//! appended to bsr-app.log in the per-user logs folder with its UTC time; stderr lines carry a "!".
//! The Windows release build is a GUI program: it attaches to a parent console when there is one.

use std::io::Write;
use std::sync::Mutex;

static FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);
/// A log over this size at start is moved to bsr-app.old.log.
const ROTATE_AT: u64 = 4 << 20;

/// "0.1.0 test 1" (BSR_APP_RELEASE at build time), else "0.1.0 dev".
pub fn version() -> String {
    format!(
        "{} {}",
        env!("CARGO_PKG_VERSION"),
        option_env!("BSR_APP_RELEASE").unwrap_or("dev")
    )
}

pub fn path() -> Option<std::path::PathBuf> {
    crate::platform::user_dirs()
        .logs
        .map(|d| d.join("bsr-app.log"))
}

/// Called first in main.
pub fn init() {
    crate::platform::attach_parent_console();
    if let Some(p) = path() {
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if std::fs::metadata(&p).is_ok_and(|m| m.len() > ROTATE_AT) {
            let _ = std::fs::rename(&p, p.with_file_name("bsr-app.old.log"));
        }
        if let Ok(f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&p)
        {
            if let Ok(mut slot) = FILE.lock() {
                *slot = Some(f);
            }
        }
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    line(
        false,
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
pub fn line(err: bool, args: std::fmt::Arguments<'_>) {
    let text = std::fmt::format(args);
    if err {
        let _ = writeln!(std::io::stderr().lock(), "{text}");
    } else {
        let _ = writeln!(std::io::stdout().lock(), "{text}");
    }
    if let Ok(mut slot) = FILE.lock() {
        if let Some(f) = slot.as_mut() {
            let _ = writeln!(f, "{} {}{text}", utc_now(), if err { "! " } else { "" });
        }
    }
}

/// (year, month, day) of a day count since 1970-01-01: H. Hinnant's civil_from_days.
pub fn civil_from_days(days: i64) -> (i64, i64, i64) {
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
    let d = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let secs = d.as_secs() as i64;
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3600,
        rem / 60 % 60,
        rem % 60,
        d.subsec_millis()
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_label() {
        let v = super::version();
        assert!(v.starts_with(env!("CARGO_PKG_VERSION")));
        assert!(v.ends_with(option_env!("BSR_APP_RELEASE").unwrap_or("dev")));
    }

    #[test]
    fn utc_format() {
        let t = super::utc_now();
        assert_eq!(t.len(), 24, "{t}");
        assert!(t.starts_with("20") && t.ends_with('Z'), "{t}");
    }
}
