use super::ShellProfile;
use crate::app::App;
use crate::cli::Launch;
use crate::platform;

pub(super) fn finish(app: &mut App, launch: &Launch, shell_profile: Option<&ShellProfile>) {
    let wav = app.audio.finish();
    let mut report = app.report();
    report["mix"] = wav.map_or(serde_json::Value::Null, |p| {
        serde_json::json!(p.display().to_string())
    });
    if let Some(profile) = shell_profile {
        report["shellProfile"] = profile.json();
    }
    if let Some(path) = &launch.opts.report {
        if let Err(e) = std::fs::write(path, serde_json::to_string_pretty(&report).unwrap()) {
            eprintln!("report {}: {e}", path.display());
        }
    }
    let threads: Vec<serde_json::Value> = platform::thread_cpu()
        .into_iter()
        .map(|group| {
            serde_json::json!([
                group.name,
                group.threads,
                (group.cpu_ms * 10.0).round() / 10.0
            ])
        })
        .collect();
    println!(
        "{}",
        serde_json::json!({"event": "threads", "threads": threads, "videoDecode": crate::video::STATS.json(), "cinemaTickMs": (app.cinema_tick_ms() * 10.0).round() / 10.0})
    );
    println!(
        "{}",
        serde_json::json!({"event": "exit", "frames": app.frames, "firstFrameMs": app.first_frame_ms, "readyMs": app.ready_ms})
    );
}
