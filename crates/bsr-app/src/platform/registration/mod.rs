#[cfg(any(target_os = "linux", test))]
pub(super) mod desktop_entry;
#[cfg(any(windows, test))]
pub(super) mod progids;

/// The registered commands' switches before `--open` / `--url`: the instance's name unless it is the real one.
pub(super) fn instance_switch(instance: Option<&str>) -> String {
    match instance.filter(|n| *n != "default") {
        Some(n) => format!("--instance-name {n} "),
        None => String::new(),
    }
}
