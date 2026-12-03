//! HTTP, the disk cache and local file reads on a pool of worker threads; replies come back through [`Net::poll`].
//! Immutable URLs are cached on disk by URL (plays offline); mutable API answers stay in memory for 5 minutes (the
//! page's sessionStorage rule).

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MUTABLE_TTL: Duration = Duration::from_secs(300);
const WORKERS: usize = 4;
/// A Vivify map's zip is up to ~100 MB.
const MAX_BODY: u64 = 1 << 30;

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

#[derive(Clone, Debug)]
pub struct Job {
    pub id: u64,
    pub target: Target,
    pub cache: Cache,
    pub gunzip: bool,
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
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.status {
            Some(s) => write!(f, "{s} {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

struct Shared {
    dir: Option<PathBuf>,
    memory: Mutex<HashMap<String, (Instant, Vec<u8>)>>,
    agent: ureq::Agent,
    /// URL substrings that fail (tests).
    offline: Vec<String>,
    /// Disk cache cap in bytes (0: none).
    cap: AtomicU64,
    /// Files this process read or wrote: never evicted while it runs.
    in_use: Mutex<HashSet<String>>,
    /// Bytes written since the last eviction pass.
    written: AtomicU64,
    /// Eviction only logs its plan.
    dry: AtomicBool,
    /// Test switches: --fail-once patterns, the --net-throttle-mbps link (bytes/s; 0: none) and the time it is busy
    /// until, --hold-request patterns (never go out, never answer).
    fail_once: Mutex<Vec<String>>,
    throttle: AtomicU64,
    busy_until: Mutex<Option<Instant>>,
    hold: Mutex<Vec<String>>,
}

impl Shared {
    /// --net-throttle-mbps: waits until one shared link had time for `n` more bytes.
    fn pace(&self, n: usize) {
        let rate = self.throttle.load(Ordering::Relaxed);
        if rate == 0 {
            return;
        }
        let wait = {
            let mut b = self.busy_until.lock().unwrap();
            let now = Instant::now();
            let start = b.filter(|t| *t > now).unwrap_or(now);
            let until = start + Duration::from_secs_f64(n as f64 / rate as f64);
            *b = Some(until);
            until.saturating_duration_since(now)
        };
        std::thread::sleep(wait);
    }

    /// --hold-request: a held URL's thread waits here for good.
    fn wait_if_held(&self, url: &str) {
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

    fn is_offline(&self, url: &str) -> bool {
        self.offline.iter().any(|o| url.contains(o.as_str()))
    }

    /// --fail-once: whether this request fails (its pattern used up).
    fn fails_once(&self, url: &str) -> bool {
        let mut f = self.fail_once.lock().unwrap();
        match f.iter().position(|p| url.contains(p.as_str())) {
            Some(k) => {
                f.remove(k);
                true
            }
            None => false,
        }
    }

    /// The test switches before a request: held, offline, --fail-once.
    fn test_failure(&self, url: &str) -> Option<&'static str> {
        self.wait_if_held(url);
        if self.is_offline(url) {
            return Some("offline (test switch)");
        }
        self.fails_once(url)
            .then_some("a failure made by --fail-once")
    }
}

/// Marks a cached file used now: its mtime is the eviction's LRU order.
fn touch(path: &Path) {
    if let Ok(f) = std::fs::File::options().write(true).open(path) {
        let _ = f.set_modified(std::time::SystemTime::now());
    }
}

/// Writes to a temporary name and renames, so a crash leaves no half file.
fn write_atomic(path: &Path, tmp_extension: &str, bytes: &[u8]) -> bool {
    let tmp = path.with_extension(tmp_extension);
    let written = std::fs::write(&tmp, bytes).is_ok();
    if written {
        let _ = std::fs::rename(&tmp, path);
    }
    written
}

fn read_paced(shared: &Shared, reader: &mut impl Read, limit: usize) -> std::io::Result<Vec<u8>> {
    let mut all = Vec::new();
    let mut buf = vec![0u8; 64 << 10];
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            return Ok(all);
        }
        shared.pace(n);
        all.extend_from_slice(&buf[..n]);
        if all.len() > limit {
            return Err(std::io::Error::other("the body is too large"));
        }
    }
}

/// An HTTP error body without its `ERROR: [youtube] id: ` prefix, at most 200 characters.
fn refusal_text(response: &mut ureq::http::Response<ureq::Body>) -> Option<String> {
    let mut b = Vec::new();
    let _ = response
        .body_mut()
        .with_config()
        .limit(4096)
        .reader()
        .take(4096)
        .read_to_end(&mut b);
    let text = String::from_utf8_lossy(&b).trim().to_owned();
    let mut t = text.as_str();
    if t.len() >= 6 && t[..6].eq_ignore_ascii_case("ERROR:") {
        t = t[6..].trim_start();
        if t.starts_with('[') {
            if let Some(e) = t.find(']') {
                t = t[e + 1..].trim_start();
            }
        }
        // [^:\s]+:\s*
        if let Some(c) = t.find(':') {
            if c > 0 && !t[..c].contains(char::is_whitespace) {
                t = t[c + 1..].trim_start();
            }
        }
    }
    (!t.is_empty()).then(|| t.chars().take(200).collect())
}

/// Over the cap: names to remove, least recently used first and never one in use, until under 90 % of the cap.
/// Entries are (name, bytes, last use).
pub fn plan_eviction(
    entries: &[(String, u64, std::time::SystemTime)],
    cap: u64,
    in_use: &HashSet<String>,
) -> Vec<String> {
    let total: u64 = entries.iter().map(|e| e.1).sum();
    if cap == 0 || total <= cap {
        return Vec::new();
    }
    let target = cap / 10 * 9;
    let mut order: Vec<&(String, u64, std::time::SystemTime)> = entries.iter().collect();
    order.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.0.cmp(&b.0)));
    let mut left = total;
    let mut out = Vec::new();
    for e in order {
        if left <= target {
            break;
        }
        if in_use.contains(&e.0) {
            continue;
        }
        left -= e.1;
        out.push(e.0.clone());
    }
    out
}

#[cfg(test)]
mod eviction_tests {
    use super::plan_eviction;
    use std::collections::HashSet;
    use std::time::{Duration, UNIX_EPOCH};

    #[test]
    fn least_recently_used_first_never_in_use() {
        let t = |s: u64| UNIX_EPOCH + Duration::from_secs(s);
        let e = vec![
            ("a".to_owned(), 400, t(30)),
            ("b".to_owned(), 300, t(10)),
            ("c".to_owned(), 300, t(20)),
            ("d".to_owned(), 100, t(5)),
        ];
        assert!(plan_eviction(&e, 1100, &HashSet::new()).is_empty());
        // 1100 over a cap of 1000: down to 900, oldest first.
        assert_eq!(plan_eviction(&e, 1000, &HashSet::new()), vec!["d", "b"]);
        let used: HashSet<String> = ["b".to_owned()].into();
        assert_eq!(plan_eviction(&e, 1000, &used), vec!["d", "c"]);
        let all: HashSet<String> = e.iter().map(|x| x.0.clone()).collect();
        assert!(plan_eviction(&e, 100, &all).is_empty());
        assert!(plan_eviction(&e, 0, &HashSet::new()).is_empty());
    }
}

/// A symbolic link, a junction or any other Windows reparse point (metadata not followed).
fn is_link(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

/// The canonical cache root when it is a real folder, not a link; None refuses every removal.
pub fn eviction_root(dir: &Path) -> Option<PathBuf> {
    let meta = std::fs::symlink_metadata(dir).ok()?;
    if !meta.is_dir() || is_link(&meta) {
        return None;
    }
    std::fs::canonicalize(dir).ok()
}

/// The eviction's guard: the path to remove only when `name` is a bare name of a plain file (not a link) directly
/// inside `root`, so nothing outside the root is ever removed.
pub fn evictable(root: &Path, name: &str) -> Option<PathBuf> {
    let mut parts = Path::new(name).components();
    if !matches!(
        (parts.next(), parts.next()),
        (Some(std::path::Component::Normal(_)), None)
    ) || name.contains(['/', '\\', ':'])
    {
        return None;
    }
    let path = root.join(name);
    let meta = std::fs::symlink_metadata(&path).ok()?;
    if !meta.file_type().is_file() || is_link(&meta) {
        return None;
    }
    let canon = std::fs::canonicalize(&path).ok()?;
    (canon.parent() == Some(root)).then_some(canon)
}

fn evict(shared: &Shared) -> Option<(usize, u64, u64)> {
    let dir = shared.dir.as_ref()?;
    let r = evict_dir(
        dir,
        shared.cap.load(Ordering::Relaxed),
        &shared.in_use.lock().unwrap().clone(),
        shared.dry.load(Ordering::Relaxed),
    );
    shared.written.store(0, Ordering::Relaxed);
    r
}

/// One pass over the finished files (`.part` files are writes in flight) through the guard: (files, bytes) removed
/// (dry: planned) and the folder's total before.
pub fn evict_dir(
    dir: &Path,
    cap: u64,
    in_use: &HashSet<String>,
    dry: bool,
) -> Option<(usize, u64, u64)> {
    let Some(root) = eviction_root(dir) else {
        println!(
            "{}",
            serde_json::json!({"event": "cacheEvictRefused", "dir": dir.display().to_string(), "why": "not a real folder (missing, a link, a junction or another reparse point)"})
        );
        return None;
    };
    let entries: Vec<(String, u64, std::time::SystemTime)> = std::fs::read_dir(&root)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let m = std::fs::symlink_metadata(e.path()).ok()?;
            (m.is_file() && !is_link(&m) && !name.contains(".part"))
                .then(|| (name, m.len(), m.modified().unwrap_or(std::time::UNIX_EPOCH)))
        })
        .collect();
    let total: u64 = entries.iter().map(|e| e.1).sum();
    let plan = plan_eviction(&entries, cap, in_use);
    let mut bytes = 0;
    let mut n = 0;
    for name in &plan {
        let Some(e) = entries.iter().find(|e| e.0 == *name) else {
            continue;
        };
        let Some(path) = evictable(&root, name) else {
            println!(
                "{}",
                serde_json::json!({"event": "cacheEvictKept", "name": name, "why": "the guard refused it"})
            );
            continue;
        };
        if dry || std::fs::remove_file(&path).is_ok() {
            bytes += e.1;
            n += 1;
            let age =
                e.2.duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs());
            println!(
                "{}",
                serde_json::json!({"event": "cacheEvicted", "name": name, "bytes": e.1, "lastUse": age, "dry": dry})
            );
        }
    }
    Some((n, bytes, total))
}

#[cfg(test)]
mod guard_tests {
    use super::{evict_dir, evictable, eviction_root};
    use std::collections::HashSet;
    use std::path::PathBuf;

    /// Beside the test binary, unique per run.
    fn fresh(tag: &str) -> PathBuf {
        let base = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join(format!(
                "bsr-evict-test-{tag}-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
        std::fs::create_dir_all(&base).unwrap();
        base
    }

    /// Only what the guard would allow; nothing is removed.
    #[test]
    fn guard_stays_inside_the_root() {
        let base = fresh("guard");
        let root_dir = base.join("cache");
        let outside = base.join("outside");
        std::fs::create_dir_all(root_dir.join("sub")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(root_dir.join("a.bin"), b"a").unwrap();
        std::fs::write(outside.join("b.bin"), b"b").unwrap();
        let root = eviction_root(&root_dir).unwrap();
        assert!(evictable(&root, "a.bin").is_some());
        for bad in [
            "../outside/b.bin",
            "..\\outside\\b.bin",
            "..",
            ".",
            "sub",
            "missing.bin",
            "sub/../a.bin",
            "C:b.bin",
        ] {
            assert!(evictable(&root, bad).is_none(), "{bad}");
        }
        let abs = outside.join("b.bin").display().to_string();
        assert!(evictable(&root, &abs).is_none(), "{abs}");
        // Junctions as the root and inside it (mklink /J needs no privilege).
        #[cfg(windows)]
        {
            let link = base.join("cache-junction");
            let made = std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J"])
                .arg(&link)
                .arg(&outside)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);
            if made {
                assert!(eviction_root(&link).is_none(), "a junction root");
                let inner = root_dir.join("j");
                let made2 = std::process::Command::new("cmd")
                    .args(["/C", "mklink", "/J"])
                    .arg(&inner)
                    .arg(&outside)
                    .output()
                    .map(|o| o.status.success())
                    .unwrap_or(false);
                if made2 {
                    assert!(evictable(&root, "j").is_none(), "a junction inside");
                }
            } else {
                println!("mklink /J unavailable: the junction cases skipped");
            }
        }
        assert!(outside.join("b.bin").is_file());
    }

    /// Removes files: runs only with BSR_EVICT_TEST_ROOT naming a fresh throwaway folder.
    #[test]
    fn evicts_only_inside_the_root() {
        let Ok(base) = std::env::var("BSR_EVICT_TEST_ROOT") else {
            println!("BSR_EVICT_TEST_ROOT not set: the removal case skipped");
            return;
        };
        let base = PathBuf::from(base);
        let root_dir = base.join("cache");
        let outside = base.join("outside");
        std::fs::create_dir_all(&root_dir).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let t = |s: u64| std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000 + s);
        for (name, size, at) in [
            ("old1", 300, 1),
            ("old2", 300, 2),
            ("used", 300, 0),
            ("new", 300, 9),
        ] {
            let p = root_dir.join(name);
            std::fs::write(&p, vec![7u8; size]).unwrap();
            std::fs::File::options()
                .write(true)
                .open(&p)
                .unwrap()
                .set_modified(t(at))
                .unwrap();
        }
        std::fs::write(outside.join("kept.bin"), vec![9u8; 300]).unwrap();
        std::fs::hard_link(outside.join("kept.bin"), root_dir.join("link")).unwrap();
        std::fs::File::options()
            .write(true)
            .open(root_dir.join("link"))
            .unwrap()
            .set_modified(t(3))
            .unwrap();
        // 1500 bytes over a cap of 1000: down to 900; "used" is the oldest but in use.
        let used: HashSet<String> = ["used".to_owned()].into();
        let (n, bytes, total) = evict_dir(&root_dir, 1000, &used, false).unwrap();
        assert_eq!((n, bytes, total), (2, 600, 1500));
        let left: Vec<String> = {
            let mut v: Vec<String> = std::fs::read_dir(&root_dir)
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            v.sort();
            v
        };
        assert_eq!(left, ["link", "new", "used"]);
        // The hard link's name in the root goes; the file outside keeps its bytes.
        let (n2, _, _) = evict_dir(&root_dir, 700, &used, false).unwrap();
        assert_eq!(n2, 1);
        assert!(!root_dir.join("link").exists());
        assert_eq!(
            std::fs::read(outside.join("kept.bin")).unwrap(),
            vec![9u8; 300]
        );
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
pub enum Stream {
    Data(Vec<u8>),
    Done {
        from: &'static str,
        status: Option<u16>,
        ms: f64,
        bytes: usize,
    },
    /// `refusal`: an HTTP error's body text, or "HTTP <n>".
    Failed {
        status: Option<u16>,
        message: String,
        refusal: Option<String>,
    },
}

/// Range requests of one URL (a video's far seeks, a streamed replay), streamed, never through the disk cache.
#[derive(Clone)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Opener {
    shared: Arc<Shared>,
    pub url: String,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Opener {
    pub fn open(&self, from: u64) -> Receiver<Stream> {
        self.open_range(from, None)
    }

    /// Bytes [from, to); `to` None: to the end.
    pub fn open_range(&self, from: u64, to: Option<u64>) -> Receiver<Stream> {
        let (tx, rx) = channel();
        let range = match to {
            Some(t) => format!("bytes={from}-{}", t.saturating_sub(1)),
            None => format!("bytes={from}-"),
        };
        let (shared, url) = (self.shared.clone(), self.url.clone());
        let _ = std::thread::Builder::new().name("net range".into()).spawn(move || {
            let t = Instant::now();
            if let Some(why) = shared.test_failure(&url) {
                let _ = tx.send(Stream::Failed { status: None, message: why.into(), refusal: None });
                return;
            }
            let mut response = match shared.agent.get(&url).header("Range", range).call() {
                Ok(r) => r,
                Err(e) => {
                    let _ = tx.send(Stream::Failed { status: None, message: e.to_string(), refusal: None });
                    return;
                }
            };
            let status = response.status().as_u16();
            if status != 206 {
                let refusal = (!(200..300).contains(&status)).then(|| refusal_text(&mut response).unwrap_or_else(|| format!("HTTP {status}")));
                let _ = tx.send(Stream::Failed { status: Some(status), message: format!("range {from}- answered {status}"), refusal });
                return;
            }
            let mut reader = response.body_mut().with_config().limit(MAX_BODY).reader();
            let mut buf = vec![0u8; 64 << 10];
            let mut n_all = 0usize;
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        shared.pace(n);
                        n_all += n;
                        if tx.send(Stream::Data(buf[..n].to_vec())).is_err() {
                            println!("{}", serde_json::json!({"event": "request", "url": url, "range": from, "from": "net", "status": status, "ms": (t.elapsed().as_secs_f64() * 10000.0).round() / 10.0, "bytes": n_all, "error": "dropped (not needed any more)"}));
                            return;
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Stream::Failed { status: Some(status), message: e.to_string(), refusal: None });
                        return;
                    }
                }
            }
            println!("{}", serde_json::json!({"event": "request", "url": url, "range": from, "from": "net", "status": status, "ms": (t.elapsed().as_secs_f64() * 10000.0).round() / 10.0, "bytes": n_all, "error": null}));
            let _ = tx.send(Stream::Done { from: "net", status: Some(status), ms: t.elapsed().as_secs_f64() * 1000.0, bytes: n_all });
        });
        rx
    }
}

pub struct Net {
    tx: Option<Sender<Job>>,
    rx: Receiver<Reply>,
    next: u64,
    workers: Vec<std::thread::JoinHandle<()>>,
    /// Replies per source.
    pub counts: HashMap<&'static str, u32>,
    shared: Arc<Shared>,
}

/// Linux: rustls with ring (the AppImage runs on distributions with other OpenSSL versions) and the system's
/// certificates.
#[cfg(target_os = "linux")]
fn linux_tls() -> ureq::tls::TlsConfig {
    let found = rustls_native_certs::load_native_certs();
    for e in &found.errors {
        eprintln!("TLS: the system's certificates: {e}");
    }
    let certs: Vec<ureq::tls::Certificate<'static>> = found
        .certs
        .iter()
        .map(|c| ureq::tls::Certificate::from_der(c.as_ref()).to_owned())
        .collect();
    println!(
        "{}",
        serde_json::json!({"event": "tlsRoots", "certificates": certs.len(), "errors": found.errors.len(), "provider": "rustls+ring"})
    );
    ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .root_certs(ureq::tls::RootCerts::new_with_certs(&certs))
        .build()
}

fn agent() -> ureq::Agent {
    // The OS's TLS and certificate store: SChannel on Windows, Security.framework on Apple.
    #[cfg(not(target_os = "linux"))]
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    #[cfg(target_os = "linux")]
    let tls = linux_tls();
    let os = if cfg!(windows) {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else if cfg!(target_os = "linux") {
        "Linux"
    } else {
        "native"
    };
    let config = ureq::Agent::config_builder()
        .tls_config(tls)
        .user_agent(format!(
            "BeatLeaderReplays/{} ({os})",
            env!("CARGO_PKG_VERSION")
        ))
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(120)))
        .build();
    ureq::Agent::new_with_config(config)
}

/// The URL's FNV-1a hash and its last path segment (readable in a file listing).
fn cache_name(url: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in url.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    let tail: String = url
        .rsplit('/')
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-' || *c == '_')
        .take(48)
        .collect();
    format!("{h:016x}-{tail}")
}

fn inflate(bytes: Vec<u8>) -> Result<Vec<u8>, Failure> {
    let mut out = Vec::with_capacity(bytes.len() * 4);
    flate2::read::GzDecoder::new(&bytes[..])
        .read_to_end(&mut out)
        .map_err(|e| Failure {
            status: None,
            message: format!("gzip: {e}"),
        })?;
    Ok(out)
}

/// The body and its 2xx status.
fn fetch(shared: &Shared, url: &str) -> Result<(u16, Vec<u8>), Failure> {
    if let Some(why) = shared.test_failure(url) {
        return Err(Failure {
            status: None,
            message: why.into(),
        });
    }
    let mut response = shared.agent.get(url).call().map_err(|e| Failure {
        status: None,
        message: e.to_string(),
    })?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(Failure {
            status: Some(status),
            message: url.to_owned(),
        });
    }
    let body = if shared.throttle.load(Ordering::Relaxed) > 0 {
        read_paced(
            shared,
            &mut response.body_mut().with_config().limit(MAX_BODY).reader(),
            MAX_BODY as usize,
        )
    } else {
        response
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_vec()
            .map_err(std::io::Error::other)
    }
    .map_err(|e| Failure {
        status: Some(status),
        message: e.to_string(),
    })?;
    Ok((status, body))
}

/// The body, where it came from and the HTTP status of a request that went out.
fn run(shared: &Shared, job: &Job) -> (Result<Vec<u8>, Failure>, &'static str, Option<u16>) {
    let mut status = None;
    let (bytes, from) = match &job.target {
        Target::File(path) => {
            // --hold-request can name a local data file too (--data-dir).
            shared.wait_if_held(&path.display().to_string());
            (
                std::fs::read(path).map_err(|e| Failure {
                    status: None,
                    message: format!("{}: {e}", path.display()),
                }),
                "file",
            )
        }
        Target::Url(url) => {
            let disk = match (job.cache, &shared.dir) {
                (Cache::Immutable, Some(dir)) => Some(dir.join(cache_name(url))),
                _ => None,
            };
            if let Some((path, Ok(bytes))) = disk.as_ref().map(|p| (p, std::fs::read(p))) {
                shared.in_use.lock().unwrap().insert(cache_name(url));
                touch(path);
                (Ok(bytes), "disk")
            } else if let Some(bytes) = (job.cache == Cache::Mutable)
                .then(|| {
                    shared
                        .memory
                        .lock()
                        .unwrap()
                        .get(url)
                        .filter(|(at, _)| at.elapsed() < MUTABLE_TTL)
                        .map(|(_, b)| b.clone())
                })
                .flatten()
            {
                (Ok(bytes), "memory")
            } else {
                let r = fetch(shared, url).map(|(s, body)| {
                    status = Some(s);
                    body
                });
                if let Err(f) = &r {
                    status = f.status;
                }
                if let Ok(bytes) = &r {
                    if let Some(path) = &disk {
                        shared.in_use.lock().unwrap().insert(cache_name(url));
                        write_atomic(path, &format!("part{}", job.id), bytes);
                        // An eviction pass after every 64 MB written.
                        if shared
                            .written
                            .fetch_add(bytes.len() as u64, Ordering::Relaxed)
                            + bytes.len() as u64
                            > 64 << 20
                        {
                            if let Some((n, b, total)) = evict(shared) {
                                println!(
                                    "{}",
                                    serde_json::json!({"event": "cacheEvict", "files": n, "bytes": b, "total": total, "dry": shared.dry.load(Ordering::Relaxed)})
                                );
                            }
                        }
                    }
                    if job.cache == Cache::Mutable {
                        shared
                            .memory
                            .lock()
                            .unwrap()
                            .insert(url.clone(), (Instant::now(), bytes.clone()));
                    }
                }
                (r, "net")
            }
        }
    };
    (
        if job.gunzip {
            bytes.and_then(inflate)
        } else {
            bytes
        },
        from,
        status,
    )
}

impl Net {
    /// `offline`: URL substrings that fail (tests).
    pub fn new(cache_dir: Option<PathBuf>, offline: Vec<String>) -> Net {
        if let Some(d) = &cache_dir {
            let _ = std::fs::create_dir_all(d);
        }
        let shared = Arc::new(Shared {
            dir: cache_dir,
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
        });
        let (tx, jobs) = channel::<Job>();
        let jobs = Arc::new(Mutex::new(jobs));
        let (done, rx) = channel::<Reply>();
        let workers = (0..WORKERS)
            .map(|k| {
                let (jobs, done, shared) = (jobs.clone(), done.clone(), shared.clone());
                std::thread::Builder::new()
                    .name(format!("net {k}"))
                    .spawn(move || loop {
                        let job = match jobs.lock().unwrap().recv() {
                            Ok(j) => j,
                            Err(_) => return,
                        };
                        let t = Instant::now();
                        let (result, from, status) = run(&shared, &job);
                        let reply = Reply {
                            id: job.id,
                            target: job.target,
                            result,
                            from,
                            ms: t.elapsed().as_secs_f64() * 1000.0,
                            status,
                        };
                        if done.send(reply).is_err() {
                            return;
                        }
                    })
                    .expect("a network thread")
            })
            .collect();
        Net {
            tx: Some(tx),
            rx,
            next: 1,
            workers,
            counts: HashMap::new(),
            shared,
        }
    }

    /// `cap` in bytes (0: none); `dry` only logs the plan. A pass runs now on its own thread, after `delay`
    /// (--cache-evict-at).
    pub fn set_cache_cap(&self, cap: u64, dry: bool, delay: Option<Duration>) {
        self.shared.cap.store(cap, Ordering::Relaxed);
        self.shared.dry.store(dry, Ordering::Relaxed);
        let shared = self.shared.clone();
        let _ = std::thread::Builder::new().name("cache eviction".into()).spawn(move || {
            if let Some(d) = delay {
                std::thread::sleep(d);
            }
            if let Some((n, b, total)) = evict(&shared) {
                println!("{}", serde_json::json!({"event": "cacheEvict", "files": n, "bytes": b, "total": total, "cap": cap, "dry": dry}));
            }
        });
    }

    /// A body as it arrives (a video decodes while the rest downloads): the disk cache's copy in one piece, else the
    /// GET's body in pieces, cached at its end.
    pub fn stream(&self, url: &str) -> std::sync::mpsc::Receiver<Stream> {
        let (tx, rx) = channel();
        let shared = self.shared.clone();
        let url = url.to_owned();
        let _ = std::thread::Builder::new()
            .name("net stream".into())
            .spawn(move || {
                let t = Instant::now();
                // Held and --fail-once requests apply before the disk cache too.
                shared.wait_if_held(&url);
                if shared.fails_once(&url) {
                    let _ = tx.send(Stream::Failed {
                        status: None,
                        message: "a failure made by --fail-once".into(),
                        refusal: None,
                    });
                    return;
                }
                let disk = shared.dir.as_ref().map(|d| d.join(cache_name(&url)));
                shared.in_use.lock().unwrap().insert(cache_name(&url));
                if let Some((path, Ok(bytes))) = disk.as_ref().map(|p| (p, std::fs::read(p))) {
                    touch(path);
                    let n = bytes.len();
                    let _ = tx.send(Stream::Data(bytes));
                    let _ = tx.send(Stream::Done {
                        from: "disk",
                        status: None,
                        ms: t.elapsed().as_secs_f64() * 1000.0,
                        bytes: n,
                    });
                    return;
                }
                if shared.is_offline(&url) {
                    let _ = tx.send(Stream::Failed {
                        status: None,
                        message: "offline (test switch)".into(),
                        refusal: None,
                    });
                    return;
                }
                let mut response = match shared.agent.get(&url).call() {
                    Ok(r) => r,
                    Err(e) => {
                        let _ = tx.send(Stream::Failed {
                            status: None,
                            message: e.to_string(),
                            refusal: None,
                        });
                        return;
                    }
                };
                let status = response.status().as_u16();
                if !(200..300).contains(&status) {
                    let refusal = Some(
                        refusal_text(&mut response).unwrap_or_else(|| format!("HTTP {status}")),
                    );
                    let _ = tx.send(Stream::Failed {
                        status: Some(status),
                        message: url.clone(),
                        refusal,
                    });
                    return;
                }
                let mut reader = response.body_mut().with_config().limit(MAX_BODY).reader();
                let mut all = Vec::new();
                let paced = shared.throttle.load(Ordering::Relaxed) > 0;
                let mut buf = vec![0u8; if paced { 64 << 10 } else { 256 << 10 }];
                loop {
                    match reader.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            shared.pace(n);
                            all.extend_from_slice(&buf[..n]);
                            if tx.send(Stream::Data(buf[..n].to_vec())).is_err() {
                                return;
                            }
                        }
                        Err(e) => {
                            let _ = tx.send(Stream::Failed {
                                status: Some(status),
                                message: e.to_string(),
                                refusal: None,
                            });
                            return;
                        }
                    }
                }
                if let Some(path) = &disk {
                    write_atomic(path, "partstream", &all);
                }
                let _ = tx.send(Stream::Done {
                    from: "net",
                    status: Some(status),
                    ms: t.elapsed().as_secs_f64() * 1000.0,
                    bytes: all.len(),
                });
            });
        rx
    }

    /// A GET outside the worker pool, so low-priority pictures never delay a load's requests.
    pub fn get_aside(&self, url: &str, cache: Cache) -> Receiver<Reply> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1 << 40);
        let (tx, rx) = channel();
        let shared = self.shared.clone();
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let job = Job {
            id,
            target: Target::Url(url.to_owned()),
            cache,
            gunzip: false,
        };
        let _ = std::thread::Builder::new()
            .name("net aside".into())
            .spawn(move || {
                let t = Instant::now();
                let (result, from, status) = run(&shared, &job);
                let _ = tx.send(Reply {
                    id,
                    target: job.target,
                    result,
                    from,
                    ms: t.elapsed().as_secs_f64() * 1000.0,
                    status,
                });
            });
        rx
    }

    pub fn opener(&self, url: &str) -> Opener {
        Opener {
            shared: self.shared.clone(),
            url: url.to_owned(),
        }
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
        self.send(Target::Url(url.to_owned()), cache, gunzip)
    }

    pub fn file(&mut self, path: &Path, gunzip: bool) -> u64 {
        self.send(Target::File(path.to_owned()), Cache::None, gunzip)
    }

    fn send(&mut self, target: Target, cache: Cache, gunzip: bool) -> u64 {
        let id = self.next;
        self.next += 1;
        let _ = self.tx.as_ref().unwrap().send(Job {
            id,
            target,
            cache,
            gunzip,
        });
        id
    }

    pub fn poll(&mut self) -> Vec<Reply> {
        let replies: Vec<Reply> = self.rx.try_iter().collect();
        for r in &replies {
            *self.counts.entry(r.from).or_default() += 1;
        }
        replies
    }
}

impl Drop for Net {
    fn drop(&mut self) {
        self.tx = None;
        for w in self.workers.drain(..) {
            let _ = w.join();
        }
    }
}
