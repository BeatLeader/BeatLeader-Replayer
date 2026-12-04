use std::path::Path;

use crate::platform::threads::{group_threads, ThreadGroup};

pub(crate) use crate::platform::unix::process_cpu_seconds;

pub(crate) fn thread_cpu() -> Vec<ThreadGroup> {
    // SAFETY: a plain query
    let ticks_per_second = unsafe { libc::sysconf(libc::_SC_CLK_TCK) };
    let ticks_per_second = if ticks_per_second > 0 {
        ticks_per_second as f64
    } else {
        100.0
    };
    let threads = std::fs::read_dir("/proc/self/task")
        .map(|dir| {
            dir.flatten()
                .filter_map(|task| thread_times(&task.path(), ticks_per_second))
                .collect()
        })
        .unwrap_or_default();
    group_threads(threads)
}

/// (comm, user + system ms)
fn thread_times(task: &Path, ticks_per_second: f64) -> Option<(String, f64)> {
    let name = std::fs::read_to_string(task.join("comm"))
        .map(|s| s.trim_end().to_owned())
        .unwrap_or_default();
    let stat = std::fs::read_to_string(task.join("stat")).ok()?;
    // after the command's closing parenthesis: utime and stime are fields 14 and 15 of the whole line
    let after_command = &stat[stat.rfind(')')? + 1..];
    let fields: Vec<&str> = after_command.split_whitespace().collect();
    let ticks = |i: usize| {
        fields
            .get(i)
            .and_then(|v| v.parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    Some((name, (ticks(11) + ticks(12)) / ticks_per_second * 1000.0))
}
