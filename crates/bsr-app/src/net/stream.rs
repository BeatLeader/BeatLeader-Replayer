//! Bodies as they arrive: a GET through the disk cache, and range requests of one URL.

use std::io::Read;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Instant;

use super::fetch::{cache_name, refusal_text, touch, write_atomic};
use super::shared::{Shared, FAILED_ONCE, OFFLINE};
use super::{Net, MAX_BODY};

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

fn send_failed(tx: &Sender<Stream>, status: Option<u16>, message: String) {
    let _ = tx.send(Stream::Failed {
        status,
        message,
        refusal: None,
    });
}

fn elapsed_ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.0
}

/// Range requests of one URL (a video's far seeks, a streamed replay), never through the disk cache.
#[derive(Clone)]
pub struct Opener {
    shared: Arc<Shared>,
    pub url: String,
}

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
        let _ = std::thread::Builder::new()
            .name("net range".into())
            .spawn(move || Self::get_range(&shared, &url, from, range, &tx));
        rx
    }

    fn get_range(shared: &Shared, url: &str, from: u64, range: String, tx: &Sender<Stream>) {
        let t = Instant::now();
        if let Some(why) = shared.test_failure(url) {
            send_failed(tx, None, why.into());
            return;
        }
        let mut response = match shared.agent.get(url).header("Range", range).call() {
            Ok(r) => r,
            Err(e) => {
                send_failed(tx, None, e.to_string());
                return;
            }
        };
        let status = response.status().as_u16();
        if status != 206 {
            let refusal = (!(200..300).contains(&status))
                .then(|| refusal_text(&mut response).unwrap_or_else(|| format!("HTTP {status}")));
            let _ = tx.send(Stream::Failed {
                status: Some(status),
                message: format!("range {from}- answered {status}"),
                refusal,
            });
            return;
        }
        let mut reader = response.body_mut().with_config().limit(MAX_BODY).reader();
        let mut buf = vec![0u8; 64 << 10];
        let mut total = 0usize;
        let log = |total: usize, error: Option<&str>| {
            println!(
                "{}",
                serde_json::json!({"event": "request", "url": url, "range": from, "from": "net", "status": status, "ms": (t.elapsed().as_secs_f64() * 10000.0).round() / 10.0, "bytes": total, "error": error})
            );
        };
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    shared.pace(n);
                    total += n;
                    if tx.send(Stream::Data(buf[..n].to_vec())).is_err() {
                        log(total, Some("dropped (not needed any more)"));
                        return;
                    }
                }
                Err(e) => {
                    send_failed(tx, Some(status), e.to_string());
                    return;
                }
            }
        }
        log(total, None);
        let _ = tx.send(Stream::Done {
            from: "net",
            status: Some(status),
            ms: elapsed_ms(t),
            bytes: total,
        });
    }
}

impl Net {
    /// A body as it arrives (a video decodes while the rest downloads): the disk cache's copy in one piece, else the
    /// GET's body in pieces, cached at its end.
    pub fn stream(&self, url: &str) -> Receiver<Stream> {
        let (tx, rx) = channel();
        let shared = self.shared.clone();
        let url = url.to_owned();
        let _ = std::thread::Builder::new()
            .name("net stream".into())
            .spawn(move || stream_get(&shared, &url, &tx));
        rx
    }

    pub fn opener(&self, url: &str) -> Opener {
        Opener {
            shared: self.shared.clone(),
            url: url.to_owned(),
        }
    }
}

fn stream_get(shared: &Shared, url: &str, tx: &Sender<Stream>) {
    let t = Instant::now();
    // Held and --fail-once requests apply before the disk cache too.
    shared.wait_if_held(url);
    if shared.fails_once(url) {
        send_failed(tx, None, FAILED_ONCE.into());
        return;
    }
    let disk = shared.dir.as_ref().map(|d| d.join(cache_name(url)));
    shared.in_use.lock().unwrap().insert(cache_name(url));
    if let Some((path, Ok(bytes))) = disk.as_ref().map(|p| (p, std::fs::read(p))) {
        touch(path);
        let n = bytes.len();
        let _ = tx.send(Stream::Data(bytes));
        let _ = tx.send(Stream::Done {
            from: "disk",
            status: None,
            ms: elapsed_ms(t),
            bytes: n,
        });
        return;
    }
    if shared.is_offline(url) {
        send_failed(tx, None, OFFLINE.into());
        return;
    }
    let mut response = match shared.agent.get(url).call() {
        Ok(r) => r,
        Err(e) => {
            send_failed(tx, None, e.to_string());
            return;
        }
    };
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        let refusal = Some(refusal_text(&mut response).unwrap_or_else(|| format!("HTTP {status}")));
        let _ = tx.send(Stream::Failed {
            status: Some(status),
            message: url.to_owned(),
            refusal,
        });
        return;
    }
    let mut reader = response.body_mut().with_config().limit(MAX_BODY).reader();
    let mut all = Vec::new();
    let mut buf = vec![
        0u8;
        if shared.throttled() {
            64 << 10
        } else {
            256 << 10
        }
    ];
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
                send_failed(tx, Some(status), e.to_string());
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
        ms: elapsed_ms(t),
        bytes: all.len(),
    });
}
