//! One job on a worker: a local file, or a URL through the disk and memory caches.

use std::io::Read;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::Instant;

use super::eviction::evict;
use super::shared::Shared;
use super::{Cache, Failure, Job, Target, MUTABLE_TTL};
use crate::account::{self, HttpRequest, HttpResponse, Method};

/// An eviction pass after this many bytes written.
const EVICT_AFTER_BYTES: u64 = 64 << 20;

type Outcome = (Result<Vec<u8>, Failure>, &'static str, Option<u16>);

/// Marks a cached file used now: its mtime is the eviction's LRU order.
pub(super) fn touch(path: &Path) {
    if let Ok(f) = std::fs::File::options().write(true).open(path) {
        let _ = f.set_modified(std::time::SystemTime::now());
    }
}

/// Writes to a temporary name and renames, so a crash leaves no half file.
pub(super) fn write_atomic(path: &Path, tmp_extension: &str, bytes: &[u8]) -> bool {
    let tmp = path.with_extension(tmp_extension);
    let written = std::fs::write(&tmp, bytes).is_ok();
    if written {
        let _ = std::fs::rename(&tmp, path);
    }
    written
}

pub(super) fn read_paced(
    shared: &Shared,
    reader: &mut impl Read,
    limit: usize,
) -> std::io::Result<Vec<u8>> {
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
pub(super) fn refusal_text(response: &mut ureq::http::Response<ureq::Body>) -> Option<String> {
    let mut body = Vec::new();
    let _ = response
        .body_mut()
        .with_config()
        .limit(4096)
        .reader()
        .take(4096)
        .read_to_end(&mut body);
    let text = String::from_utf8_lossy(&body).trim().to_owned();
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

/// The URL's FNV-1a hash and its last path segment (readable in a file listing).
pub(super) fn cache_name(url: &str) -> String {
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
            body: Vec::new(),
            too_big: false,
        })?;
    Ok(out)
}

fn answer_of(url: &str, sent: Result<HttpResponse, String>) -> Result<(u16, Vec<u8>), Failure> {
    let response = sent.map_err(|message| Failure {
        status: None,
        message,
        body: Vec::new(),
        too_big: false,
    })?;
    if !response.is_success() {
        return Err(Failure {
            status: Some(response.status),
            message: url.to_owned(),
            body: response.body,
            too_big: false,
        });
    }
    Ok((response.status, response.body))
}

fn too_big(status: u16, limit: u64) -> Failure {
    Failure {
        status: Some(status),
        message: ureq::Error::BodyExceedsLimit(limit).to_string(),
        body: Vec::new(),
        too_big: true,
    }
}

fn exceeds(e: &std::io::Error) -> bool {
    e.get_ref()
        .and_then(|inner| inner.downcast_ref::<ureq::Error>())
        .is_some_and(|inner| matches!(inner, ureq::Error::BodyExceedsLimit(_)))
}

/// The body and its 2xx status.
fn fetch(shared: &Shared, url: &str, limit: u64) -> Result<(u16, Vec<u8>), Failure> {
    if let Some(why) = shared.test_failure(url) {
        return Err(Failure {
            status: None,
            message: why.into(),
            body: Vec::new(),
            too_big: false,
        });
    }
    if account::takes_bearer(Method::Get, url) {
        let request = HttpRequest::new(Method::Get, url, None);
        let (status, body) = answer_of(url, account::send(shared, &request))?;
        if body.len() as u64 > limit {
            return Err(too_big(status, limit));
        }
        return Ok((status, body));
    }
    let mut response = shared.agent.get(url).call().map_err(|e| Failure {
        status: None,
        message: e.to_string(),
        body: Vec::new(),
        too_big: false,
    })?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(Failure {
            status: Some(status),
            message: url.to_owned(),
            body: Vec::new(),
            too_big: false,
        });
    }
    if response.body().content_length().is_some_and(|n| n > limit) {
        return Err(too_big(status, limit));
    }
    let body = if shared.throttled() {
        read_paced(
            shared,
            &mut response.body_mut().with_config().limit(limit).reader(),
            limit as usize,
        )
    } else {
        response
            .body_mut()
            .with_config()
            .limit(limit)
            .read_to_vec()
            .map_err(std::io::Error::other)
    }
    .map_err(|e| Failure {
        status: Some(status),
        message: e.to_string(),
        body: Vec::new(),
        too_big: exceeds(&e),
    })?;
    Ok((status, body))
}

fn api_call(shared: &Shared, request: &HttpRequest) -> Outcome {
    let result = match shared.test_failure(&request.url) {
        Some(why) => Err(Failure {
            status: None,
            message: why.into(),
            body: Vec::new(),
            too_big: false,
        }),
        None => answer_of(&request.url, account::send(shared, request)),
    };
    let status = match &result {
        Ok((status, _)) => Some(*status),
        Err(failure) => failure.status,
    };
    (result.map(|(_, body)| body), "net", status)
}

/// The body, where it came from and the HTTP status of a request that went out.
pub(super) fn run(shared: &Shared, job: &Job) -> Outcome {
    let (bytes, from, status) = match &job.target {
        Target::File(path) => {
            // --hold-request can name a local data file too (--data-dir).
            shared.wait_if_held(&path.display().to_string());
            let bytes = std::fs::read(path).map_err(|e| Failure {
                status: None,
                message: format!("{}: {e}", path.display()),
                body: Vec::new(),
                too_big: false,
            });
            (bytes, "file", None)
        }
        Target::Url(url) => match &job.call {
            Some(request) => api_call(shared, request),
            None => get_url(shared, job, url),
        },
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

fn get_url(shared: &Shared, job: &Job, url: &str) -> Outcome {
    let disk = match (job.cache, &shared.dir) {
        (Cache::Immutable, Some(dir)) => Some(dir.join(cache_name(url))),
        _ => None,
    };
    if let Some((path, Ok(bytes))) = disk.as_ref().map(|p| (p, std::fs::read(p))) {
        shared.in_use.lock().unwrap().insert(cache_name(url));
        touch(path);
        return (Ok(bytes), "disk", None);
    }
    if job.cache == Cache::Mutable {
        if let Some(bytes) = remembered(shared, url) {
            return (Ok(bytes), "memory", None);
        }
    }
    let fetched = fetch(shared, url, job.limit);
    let status = match &fetched {
        Ok((status, _)) => Some(*status),
        Err(failure) => failure.status,
    };
    let result = fetched.map(|(_, body)| body);
    if let Ok(bytes) = &result {
        if let Some(path) = &disk {
            keep_on_disk(shared, path, job.id, url, bytes);
        }
        if job.cache == Cache::Mutable {
            shared
                .memory
                .lock()
                .unwrap()
                .insert(url.to_owned(), (Instant::now(), bytes.clone()));
        }
    }
    (result, "net", status)
}

fn remembered(shared: &Shared, url: &str) -> Option<Vec<u8>> {
    let memory = shared.memory.lock().unwrap();
    memory
        .get(url)
        .filter(|(at, _)| at.elapsed() < MUTABLE_TTL)
        .map(|(_, bytes)| bytes.clone())
}

fn keep_on_disk(shared: &Shared, path: &Path, id: u64, url: &str, bytes: &[u8]) {
    shared.in_use.lock().unwrap().insert(cache_name(url));
    write_atomic(path, &format!("part{id}"), bytes);
    let written = shared
        .written
        .fetch_add(bytes.len() as u64, Ordering::Relaxed)
        + bytes.len() as u64;
    if written > EVICT_AFTER_BYTES {
        if let Some((files, removed, total)) = evict(shared) {
            println!(
                "{}",
                serde_json::json!({"event": "cacheEvict", "files": files, "bytes": removed, "total": total, "dry": shared.dry.load(Ordering::Relaxed)})
            );
        }
    }
}
