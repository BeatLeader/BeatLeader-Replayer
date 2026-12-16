/// The process' threads of one name and their summed CPU time.
#[derive(Clone, Debug)]
pub(crate) struct ThreadGroup {
    pub(crate) name: String,
    pub(crate) threads: u32,
    pub(crate) cpu_ms: f64,
}

/// Summed by name, the costliest first; the net pool's workers count as one name, the blocking pool's too.
pub(crate) fn group_threads(threads: Vec<(String, f64)>) -> Vec<ThreadGroup> {
    let mut out: Vec<ThreadGroup> = Vec::new();
    for (name, ms) in threads {
        let name = if name.is_empty() {
            "(none)".to_owned()
        } else if is_numbered(&name, "net ") {
            "net pool".to_owned()
        } else if is_numbered(&name, "blocking-") {
            "blocking pool".to_owned()
        } else {
            name
        };
        match out.iter_mut().find(|group| group.name == name) {
            Some(group) => {
                group.threads += 1;
                group.cpu_ms += ms;
            }
            None => out.push(ThreadGroup {
                name,
                threads: 1,
                cpu_ms: ms,
            }),
        }
    }
    out.sort_by(|a, b| b.cpu_ms.total_cmp(&a.cpu_ms));
    out
}

fn is_numbered(name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix)
        .is_some_and(|number| number.chars().all(|c| c.is_ascii_digit()))
}
