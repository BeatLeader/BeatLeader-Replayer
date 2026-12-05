//! What the worker threads share: the cache folder, the memory cache, the HTTP agent, the test switches.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub(super) const OFFLINE: &str = "offline (test switch)";
pub(super) const FAILED_ONCE: &str = "a failure made by --fail-once";

pub(super) struct Shared {
    pub(super) dir: Option<PathBuf>,
    pub(super) memory: Mutex<HashMap<String, (Instant, Vec<u8>)>>,
    pub(super) agent: ureq::Agent,
    /// URL substrings that fail (tests).
    offline: Vec<String>,
    /// Disk cache cap in bytes (0: none).
    pub(super) cap: AtomicU64,
    /// Files this process read or wrote: never evicted while it runs.
    pub(super) in_use: Mutex<HashSet<String>>,
    /// Bytes written since the last eviction pass.
    pub(super) written: AtomicU64,
    /// Eviction only logs its plan.
    pub(super) dry: AtomicBool,
    /// --fail-once patterns.
    pub(super) fail_once: Mutex<Vec<String>>,
    /// --net-throttle-mbps in bytes/s (0: none), and the time the throttled link is busy until.
    pub(super) throttle: AtomicU64,
    busy_until: Mutex<Option<Instant>>,
    /// --hold-request patterns: never go out, never answer.
    pub(super) hold: Mutex<Vec<String>>,
}

impl Shared {
    pub(super) fn new(dir: Option<PathBuf>, offline: Vec<String>) -> Shared {
        Shared {
            dir,
            memory: Mutex::new(HashMap::new()),
            agent: agent(),
            offline,
            cap: AtomicU64::new(0),
            in_use: Mutex::new(HashSet::new()),
            written: AtomicU64::new(0),
            dry: AtomicBool::new(false),
            fail_once: Mutex::new(Vec::new()),
            throttle: AtomicU64::new(0),
            busy_until: Mutex::new(None),
            hold: Mutex::new(Vec::new()),
        }
    }

    pub(super) fn throttled(&self) -> bool {
        self.throttle.load(Ordering::Relaxed) > 0
    }

    /// Waits until the one shared throttled link had time for `n` more bytes.
    pub(super) fn pace(&self, n: usize) {
        let rate = self.throttle.load(Ordering::Relaxed);
        if rate == 0 {
            return;
        }
        let wait = {
            let mut busy_until = self.busy_until.lock().unwrap();
            let now = Instant::now();
            let start = busy_until.filter(|t| *t > now).unwrap_or(now);
            let until = start + Duration::from_secs_f64(n as f64 / rate as f64);
            *busy_until = Some(until);
            until.saturating_duration_since(now)
        };
        std::thread::sleep(wait);
    }

    /// A held URL's thread waits here for good.
    pub(super) fn wait_if_held(&self, url: &str) {
        if self
            .hold
            .lock()
            .unwrap()
            .iter()
            .any(|p| url.contains(p.as_str()))
        {
            println!(
                "{}",
                serde_json::json!({"event": "requestHeld", "url": url})
            );
            loop {
                std::thread::sleep(Duration::from_secs(3600));
            }
        }
    }

    pub(super) fn is_offline(&self, url: &str) -> bool {
        self.offline.iter().any(|o| url.contains(o.as_str()))
    }

    /// Whether this request fails; its pattern is used up.
    pub(super) fn fails_once(&self, url: &str) -> bool {
        let mut patterns = self.fail_once.lock().unwrap();
        match patterns.iter().position(|p| url.contains(p.as_str())) {
            Some(k) => {
                patterns.remove(k);
                true
            }
            None => false,
        }
    }

    /// The test switches before a request: held, offline, --fail-once.
    pub(super) fn test_failure(&self, url: &str) -> Option<&'static str> {
        self.wait_if_held(url);
        if self.is_offline(url) {
            return Some(OFFLINE);
        }
        self.fails_once(url).then_some(FAILED_ONCE)
    }
}

pub(super) fn agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .tls_config(crate::platform::tls_config())
        .user_agent(format!(
            "BeatLeaderReplays/{} ({})",
            env!("CARGO_PKG_VERSION"),
            crate::platform::USER_AGENT_OS
        ))
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(120)))
        .build();
    ureq::Agent::new_with_config(config)
}
