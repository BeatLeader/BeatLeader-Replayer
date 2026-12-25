use std::io::Write;
use std::sync::Mutex;

use crate::app::App;
use crate::platform;
use crate::ui::Action;

static PANIC: Mutex<Option<String>> = Mutex::new(None);

pub(super) fn panic_message() -> String {
    with_log_hint(
        PANIC
            .lock()
            .ok()
            .and_then(|p| p.clone())
            .unwrap_or_else(|| "panic".into()),
    )
}

pub(super) fn with_log_hint(mut message: String) -> String {
    if let Some(dir) = platform::user_dirs().logs {
        message += &format!("\n\ncrash.log and bsr-app.log are in {}", dir.display());
    }
    message
}

pub(crate) fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panic".into());
        let at = info
            .location()
            .map(|l| format!(" at {}:{}", l.file(), l.line()))
            .unwrap_or_default();
        let text = format!("{message}{at}");
        if let Ok(mut last) = PANIC.lock() {
            *last = Some(text.clone());
        }
        if let Some(dir) = platform::user_dirs().logs {
            let _ = std::fs::create_dir_all(&dir);
            let entry = format!(
                "{:?} {} {text}\n{}\n\n",
                std::time::SystemTime::now(),
                crate::applog::version(),
                std::backtrace::Backtrace::force_capture()
            );
            if let Ok(mut file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("crash.log"))
            {
                let _ = file.write_all(entry.as_bytes());
            }
        }
        println!("{}", serde_json::json!({"event": "panic", "message": text}));
        crate::applog::flush();
        default(info);
    }));
}

pub(super) fn crash_reload(actions: Vec<Action>, app: &mut App) -> Option<bool> {
    let mut reload = None;
    for action in actions {
        match action {
            Action::Reload => reload = Some(reload.unwrap_or(false)),
            Action::ReloadNoVivify => reload = Some(true),
            Action::ReloadNoCustomModels => {
                app.custom_models_off();
                reload = Some(reload.unwrap_or(false));
            }
            _ => {}
        }
    }
    reload
}

pub(super) fn relaunch(time_ms: Option<f64>, no_vivify: bool) {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(ms) = time_ms {
        args.push("--time".into());
        args.push(format!("{}", ms.round()));
    }
    if no_vivify {
        args.push("--vivify".into());
        args.push("0".into());
    }
    platform::relaunch(&args);
}
