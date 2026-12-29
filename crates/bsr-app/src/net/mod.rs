//! HTTP, the disk cache and local file reads on a pool of worker threads; replies come back through [`Net::poll`].
//! Immutable URLs are cached on disk by URL (plays offline); mutable API answers stay in memory for 5 minutes.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod eviction;
mod fetch;
pub(crate) mod json;
mod shared;
mod stream;
mod transport;
pub(crate) mod uri;

pub use stream::{Opener, Stream};
pub(crate) use transport::AgentTransport;

use crate::account::HttpRequest;
use crate::background::Task;
use fetch::{cache_name, run, write_atomic};
use shared::Shared;

const MUTABLE_TTL: Duration = Duration::from_secs(300);
const WORKERS: usize = 4;
/// A Vivify map's zip is up to ~100 MB.
const MAX_BODY: u64 = 1 << 30;
/// `get_aside` ids start here, apart from the pool's.
const ASIDE_FIRST_ID: u64 = 1 << 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cache {
    /// The same URL always answers the same bytes: kept on disk.
    Immutable,
    /// An API answer: 5 minutes in memory.
    Mutable,
    None,
}

#[derive(Clone, Debug)]
pub enum Target {
    Url(String),
    File(PathBuf),
}

struct Job {
    id: u64,
    target: Target,
    cache: Cache,
    gunzip: bool,
    limit: u64,
    /// An API call with its method and body; its target is the URL.
    call: Option<HttpRequest>,
}

#[derive(Debug)]
pub struct Reply {
    pub id: u64,
    pub target: Target,
    pub result: Result<Vec<u8>, Failure>,
    /// "net", "disk", "memory" or "file".
    pub from: &'static str,
    pub ms: f64,
    /// Set when a request went out and was answered.
    pub status: Option<u16>,
}

#[derive(Clone, Debug)]
pub struct Failure {
    pub status: Option<u16>,
    pub message: String,
    /// An API call's error answer.
    pub body: Vec<u8>,
    pub too_big: bool,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.status {
            Some(s) => write!(f, "{s} {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl Reply {
    fn of(shared: &Shared, job: Job) -> Reply {
        let t = Instant::now();
        let (result, from, status) = run(shared, &job);
        Reply {
            id: job.id,
            target: job.target,
            result,
            from,
            ms: t.elapsed().as_secs_f64() * 1000.0,
            status,
        }
    }
}

pub struct Net {
    /// None once finished: the workers end when the queue is empty.
    tx: Option<Sender<Job>>,
    rx: Receiver<Reply>,
    next: u64,
    /// The API calls not answered yet.
    calls: HashSet<u64>,
    /// Replies per source.
    pub counts: HashMap<&'static str, u32>,
    shared: Arc<Shared>,
}

impl Net {
    /// `offline`: URL substrings that fail (tests).
    pub fn new(cache_dir: Option<PathBuf>, offline: Vec<String>) -> Net {
        if let Some(d) = &cache_dir {
            let _ = std::fs::create_dir_all(d);
        }
        let shared = Arc::new(Shared::new(cache_dir, offline));
        let (tx, jobs) = channel::<Job>();
        let jobs = Arc::new(Mutex::new(jobs));
        let (done, rx) = channel::<Reply>();
        for k in 0..WORKERS {
            let (jobs, done, shared) = (jobs.clone(), done.clone(), shared.clone());
            std::thread::Builder::new()
                .name(format!("net {k}"))
                .spawn(move || loop {
                    let job = match jobs.lock().unwrap().recv() {
                        Ok(j) => j,
                        Err(_) => return,
                    };
                    if done.send(Reply::of(&shared, job)).is_err() {
                        return;
                    }
                })
                .expect("a network thread");
        }
        Net {
            tx: Some(tx),
            rx,
            next: 1,
            calls: HashSet::new(),
            counts: HashMap::new(),
            shared,
        }
    }

    /// At exit: the API calls sent and not answered yet are waited for (a change made just before closing reaches
    /// the server); downloads still running are left.
    pub(crate) fn finish(&mut self) {
        self.tx = None;
        while !self.calls.is_empty() {
            let Ok(reply) = self.rx.recv() else {
                return;
            };
            self.calls.remove(&reply.id);
        }
    }

    /// `cap` in bytes (0: none); `dry` only logs the plan. A pass runs now on its own thread, after `delay`
    /// (--cache-evict-at).
    pub fn set_cache_cap(&self, cap: u64, dry: bool, delay: Option<Duration>) {
        self.shared.cap.store(cap, Ordering::Relaxed);
        self.shared.dry.store(dry, Ordering::Relaxed);
        let shared = self.shared.clone();
        let _ = std::thread::Builder::new()
            .name("cache eviction".into())
            .spawn(move || {
                if let Some(d) = delay {
                    std::thread::sleep(d);
                }
                if let Some((files, bytes, total)) = eviction::evict(&shared) {
                    println!(
                        "{}",
                        serde_json::json!({"event": "cacheEvict", "files": files, "bytes": bytes, "total": total, "cap": cap, "dry": dry})
                    );
                }
            });
    }

    /// A GET outside the worker pool, so low-priority pictures never delay a load's requests.
    pub(crate) fn get_aside(&self, url: &str, cache: Cache) -> Task<Reply> {
        static NEXT: AtomicU64 = AtomicU64::new(ASIDE_FIRST_ID);
        let shared = self.shared.clone();
        let job = Job {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            target: Target::Url(url.to_owned()),
            cache,
            gunzip: false,
            limit: MAX_BODY,
            call: None,
        };
        Task::spawn(move || Reply::of(&shared, job))
    }

    pub fn is_cached(&self, url: &str) -> bool {
        self.shared
            .dir
            .as_ref()
            .is_some_and(|d| d.join(cache_name(url)).is_file())
    }

    /// Caches a file put together from range requests, as the GET's body would have been.
    pub fn store(&self, url: &str, bytes: &[u8]) {
        if let Some(path) = self.shared.dir.as_ref().map(|d| d.join(cache_name(url))) {
            if write_atomic(&path, "partstream", bytes) {
                self.shared.in_use.lock().unwrap().insert(cache_name(url));
            }
        }
    }

    /// --fail-once patterns, --net-throttle-mbps (0: none), --hold-request patterns.
    pub fn set_proof_switches(&self, fail_once: Vec<String>, mbps: f64, hold: Vec<String>) {
        *self.shared.fail_once.lock().unwrap() = fail_once;
        *self.shared.hold.lock().unwrap() = hold;
        let rate = if mbps > 0.0 {
            (mbps * 1e6 / 8.0) as u64
        } else {
            0
        };
        self.shared.throttle.store(rate, Ordering::Relaxed);
    }

    pub fn get(&mut self, url: &str, cache: Cache, gunzip: bool) -> u64 {
        self.send(Target::Url(url.to_owned()), cache, gunzip, MAX_BODY, None)
    }

    pub fn get_limited(&mut self, url: &str, limit: u64) -> u64 {
        self.send(Target::Url(url.to_owned()), Cache::None, false, limit, None)
    }

    pub fn file(&mut self, path: &Path, gunzip: bool) -> u64 {
        self.send(
            Target::File(path.to_owned()),
            Cache::None,
            gunzip,
            MAX_BODY,
            None,
        )
    }

    /// An API call, never cached; BeatLeader's login endpoints get the access token.
    pub(crate) fn call(&mut self, request: HttpRequest) -> u64 {
        let target = Target::Url(request.url.clone());
        let id = self.send(target, Cache::None, false, MAX_BODY, Some(request));
        self.calls.insert(id);
        id
    }

    /// The API answers kept in memory: they were another login's.
    pub(crate) fn forget_answers(&self) {
        self.shared.memory.lock().unwrap().clear();
    }

    fn send(
        &mut self,
        target: Target,
        cache: Cache,
        gunzip: bool,
        limit: u64,
        call: Option<HttpRequest>,
    ) -> u64 {
        let id = self.next;
        self.next += 1;
        if let Some(tx) = &self.tx {
            let _ = tx.send(Job {
                id,
                target,
                cache,
                gunzip,
                limit,
                call,
            });
        }
        id
    }

    pub fn poll(&mut self) -> Vec<Reply> {
        let replies: Vec<Reply> = self.rx.try_iter().collect();
        for r in &replies {
            *self.counts.entry(r.from).or_default() += 1;
            self.calls.remove(&r.id);
        }
        replies
    }
}

#[cfg(test)]
pub(crate) mod tests;
