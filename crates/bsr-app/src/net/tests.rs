use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::{Cache, Net, Reply};

pub(crate) struct Server {
    pub(crate) url: String,
    written: Arc<AtomicU64>,
}

impl Server {
    pub(crate) fn written(&self) -> u64 {
        self.written.load(Ordering::Relaxed)
    }
}

pub(crate) fn serve(total: u64, length: Option<u64>) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/big.saber", listener.local_addr().unwrap());
    let written = Arc::new(AtomicU64::new(0));
    let count = written.clone();
    std::thread::spawn(move || {
        let Ok((mut stream, _)) = listener.accept() else {
            return;
        };
        let mut head = Vec::new();
        let mut byte = [0u8; 1];
        while !head.ends_with(b"\r\n\r\n") {
            if stream.read(&mut byte).unwrap_or(0) == 0 {
                return;
            }
            head.push(byte[0]);
        }
        let mut answer = String::from("HTTP/1.1 200 OK\r\nConnection: close\r\n");
        if let Some(n) = length {
            answer += &format!("Content-Length: {n}\r\n");
        }
        answer += "\r\n";
        if stream.write_all(answer.as_bytes()).is_err() {
            return;
        }
        let chunk = vec![7u8; 64 << 10];
        let mut sent = 0;
        while sent < total {
            let n = chunk.len().min((total - sent) as usize);
            if stream.write_all(&chunk[..n]).is_err() {
                return;
            }
            sent += n as u64;
            count.store(sent, Ordering::Relaxed);
        }
    });
    Server { url, written }
}

pub(crate) fn wait(net: &mut Net, id: u64) -> Reply {
    let start = Instant::now();
    loop {
        if let Some(reply) = net.poll().into_iter().find(|r| r.id == id) {
            return reply;
        }
        assert!(start.elapsed() < Duration::from_secs(120), "no reply");
        std::thread::sleep(Duration::from_millis(5));
    }
}

const MIB: u64 = 1 << 20;

#[test]
fn limited_gets_stop_reading_past_the_limit() {
    let server = serve(32 * MIB, None);
    let mut net = Net::new(None, Vec::new());
    let id = net.get_limited(&server.url, MIB);
    let reply = wait(&mut net, id);
    let failure = reply.result.as_ref().unwrap_err();
    assert!(failure.too_big, "{failure}");
    assert_eq!(reply.status, Some(200));
    assert!(server.written() < 16 * MIB, "{}", server.written());
}

#[test]
fn limited_gets_refuse_a_longer_content_length() {
    let server = serve(1 << 30, Some(1 << 30));
    let mut net = Net::new(None, Vec::new());
    let id = net.get_limited(&server.url, MIB);
    let reply = wait(&mut net, id);
    let failure = reply.result.as_ref().unwrap_err();
    assert!(failure.too_big, "{failure}");
    assert!(server.written() < 16 * MIB, "{}", server.written());
}

#[test]
fn limited_gets_keep_a_body_of_the_limit() {
    for length in [Some(MIB), None] {
        let server = serve(MIB, length);
        let mut net = Net::new(None, Vec::new());
        let id = net.get_limited(&server.url, MIB);
        let reply = wait(&mut net, id);
        assert_eq!(reply.result.unwrap().len() as u64, MIB, "{length:?}");
    }
}

#[test]
fn other_gets_keep_their_limit() {
    let total = 72 * MIB;
    let server = serve(total, None);
    let mut net = Net::new(None, Vec::new());
    let id = net.get(&server.url, Cache::None, false);
    let reply = wait(&mut net, id);
    assert_eq!(reply.result.unwrap().len() as u64, total);
}
