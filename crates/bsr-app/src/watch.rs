//! Local map hot reload (web/maps-folder.js LocalWatch): a change fires once the files have been quiet for QUIET (an
//! editor writes several files per save). Falls back to polling mtime and size when the watcher fails (network drives).

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant, SystemTime};

pub const QUIET: Duration = Duration::from_millis(400);
const POLL: Duration = Duration::from_millis(1000);

pub struct Watch {
    files: Vec<PathBuf>,
    _watcher: Option<notify::RecommendedWatcher>,
    rx: Option<Receiver<()>>,
    poll: Option<(Instant, Vec<Option<(SystemTime, u64)>>)>,
    changed_at: Option<Instant>,
    pub events: u64,
}

fn stamp(p: &PathBuf) -> Option<(SystemTime, u64)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

impl Watch {
    /// Watches the files' folders non-recursively; `poll` forces polling (?watch=poll).
    pub fn new(files: Vec<PathBuf>, poll: bool) -> Watch {
        use notify::Watcher;
        if poll {
            return Watch {
                poll: Some((Instant::now(), files.iter().map(stamp).collect())),
                files,
                rx: None,
                _watcher: None,
                changed_at: None,
                events: 0,
            };
        }
        let (tx, rx) = channel();
        let names = files.clone();
        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            if let Ok(e) = res {
                if e.paths.iter().any(|p| {
                    names.iter().any(|n| {
                        n == p || p.file_name() == n.file_name() && p.parent() == n.parent()
                    })
                }) {
                    let _ = tx.send(());
                }
            }
        });
        let mut dirs: Vec<PathBuf> = files
            .iter()
            .filter_map(|f| f.parent().map(|p| p.to_owned()))
            .collect();
        dirs.sort();
        dirs.dedup();
        let watcher = watcher.ok().and_then(|mut w| {
            dirs.iter()
                .all(|d| w.watch(d, notify::RecursiveMode::NonRecursive).is_ok())
                .then_some(w)
        });
        let polled = watcher.is_none();
        Watch {
            poll: polled.then(|| (Instant::now(), files.iter().map(stamp).collect())),
            files,
            rx: (!polled).then_some(rx),
            _watcher: watcher,
            changed_at: None,
            events: 0,
        }
    }

    /// Whether the files changed and have been quiet since; call once per frame.
    pub fn take(&mut self) -> bool {
        if let Some(rx) = &self.rx {
            for () in rx.try_iter() {
                self.changed_at = Some(Instant::now());
                self.events += 1;
            }
        }
        if let Some((at, stamps)) = &mut self.poll {
            if at.elapsed() >= POLL {
                *at = Instant::now();
                let now: Vec<_> = self.files.iter().map(stamp).collect();
                if now != *stamps {
                    *stamps = now;
                    self.changed_at = Some(Instant::now());
                    self.events += 1;
                }
            }
        }
        match self.changed_at {
            Some(t) if t.elapsed() >= QUIET => {
                self.changed_at = None;
                true
            }
            _ => false,
        }
    }

    pub fn polling(&self) -> bool {
        self.poll.is_some()
    }
}
