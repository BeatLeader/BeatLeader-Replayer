//! One live socket connection on its own thread: it connects (TLS as the platform's HTTP does it), then reads with a
//! short timeout so the texts to send go out between reads, and reports what the server sends.

use std::net::TcpStream;
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::time::Duration;

use tungstenite::client::IntoClientRequest;
use tungstenite::http::header::{HeaderValue, AUTHORIZATION, USER_AGENT};
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::protocol::CloseFrame;
use tungstenite::{Message, WebSocket};

use crate::platform::TlsStream;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(15);
/// The longest a text waits for a read to give way.
const READ_POLL: Duration = Duration::from_millis(25);

pub(crate) enum Inbound {
    Opened,
    Text(String),
    Binary(Vec<u8>),
    /// `code`: the close frame's (None: none came, the connect failed or the link dropped).
    Closed {
        code: Option<u16>,
        reason: String,
    },
}

enum Outbound {
    Text(String),
    Close(u16, String),
}

pub(crate) struct Connection {
    outbound: Sender<Outbound>,
    inbound: Receiver<Inbound>,
}

type Socket = WebSocket<Box<dyn TlsStream>>;

impl Connection {
    /// `token` runs on the socket's thread (a refresh may block): the upgrade's Bearer token.
    pub(crate) fn open(url: &str, token: fn() -> Option<String>) -> Connection {
        let (outbound, outgoing) = channel();
        let (incoming, inbound) = channel();
        let url = url.to_owned();
        let spawned = std::thread::Builder::new()
            .name("live socket".into())
            .spawn(move || run(&url, token(), &outgoing, &incoming));
        if let Err(e) = spawned {
            let (failed, inbound) = channel();
            let _ = failed.send(Inbound::Closed {
                code: None,
                reason: e.to_string(),
            });
            return Connection { outbound, inbound };
        }
        Connection { outbound, inbound }
    }

    pub(crate) fn send(&self, text: String) {
        let _ = self.outbound.send(Outbound::Text(text));
    }

    pub(crate) fn close(&self, code: u16, reason: &str) {
        let _ = self.outbound.send(Outbound::Close(code, reason.to_owned()));
    }

    pub(crate) fn poll(&self) -> Vec<Inbound> {
        self.inbound.try_iter().collect()
    }
}

fn connect(url: &str, token: Option<String>) -> Result<Socket, String> {
    let parsed = url::Url::parse(url).map_err(|e| e.to_string())?;
    let host = parsed.host_str().ok_or("no host")?.to_owned();
    let addresses = parsed
        .socket_addrs(|| None)
        .map_err(|e| format!("{host}: {e}"))?;
    let mut tcp = Err(format!("{host}: no address"));
    for address in addresses {
        tcp = TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).map_err(|e| e.to_string());
        if tcp.is_ok() {
            break;
        }
    }
    let tcp = tcp?;
    let _ = tcp.set_nodelay(true);
    tcp.set_read_timeout(Some(HANDSHAKE_TIMEOUT))
        .and_then(|_| tcp.set_write_timeout(Some(HANDSHAKE_TIMEOUT)))
        .map_err(|e| e.to_string())?;
    let stream: Box<dyn TlsStream> = if parsed.scheme() == "wss" {
        crate::platform::tls_stream(host.trim_matches(['[', ']']), tcp)
            .map_err(|e| e.to_string())?
    } else {
        Box::new(tcp)
    };
    let mut request = url.into_client_request().map_err(|e| e.to_string())?;
    let agent = format!(
        "BeatLeaderReplays/{} ({})",
        env!("CARGO_PKG_VERSION"),
        crate::platform::USER_AGENT_OS
    );
    if let Ok(agent) = HeaderValue::from_str(&agent) {
        request.headers_mut().insert(USER_AGENT, agent);
    }
    if let Some(Ok(bearer)) = token.map(|t| HeaderValue::from_str(&format!("Bearer {t}"))) {
        request.headers_mut().insert(AUTHORIZATION, bearer);
    }
    let (socket, _) = tungstenite::client(request, stream).map_err(|e| match e {
        tungstenite::HandshakeError::Failure(tungstenite::Error::Http(response)) => {
            format!("HTTP {}", response.status().as_u16())
        }
        e => e.to_string(),
    })?;
    let tcp = socket.get_ref().tcp();
    tcp.set_read_timeout(Some(READ_POLL))
        .and_then(|_| tcp.set_write_timeout(None))
        .map_err(|e| e.to_string())?;
    Ok(socket)
}

fn waiting(e: &tungstenite::Error) -> bool {
    matches!(e, tungstenite::Error::Io(io) if matches!(io.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut))
}

fn run(
    url: &str,
    token: Option<String>,
    outgoing: &Receiver<Outbound>,
    incoming: &Sender<Inbound>,
) {
    let closed = |code: Option<u16>, reason: String| {
        let _ = incoming.send(Inbound::Closed { code, reason });
    };
    let mut socket = match connect(url, token) {
        Ok(s) => s,
        Err(why) => return closed(None, why),
    };
    if incoming.send(Inbound::Opened).is_err() {
        let _ = socket.close(None);
        return;
    }
    loop {
        loop {
            match outgoing.try_recv() {
                Ok(Outbound::Text(text)) => {
                    if let Err(e) = socket.send(Message::text(text)) {
                        return closed(None, e.to_string());
                    }
                }
                Ok(Outbound::Close(code, reason)) => {
                    let frame = CloseFrame {
                        code: CloseCode::from(code),
                        reason: reason.into(),
                    };
                    let _ = socket.close(Some(frame));
                    let _ = socket.flush();
                    return;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    let _ = socket.close(None);
                    let _ = socket.flush();
                    return;
                }
            }
        }
        let message = match socket.read() {
            Ok(Message::Text(text)) => Inbound::Text(text.as_str().to_owned()),
            Ok(Message::Binary(bytes)) => Inbound::Binary(bytes.to_vec()),
            Ok(Message::Close(frame)) => {
                let (code, reason) = frame.map_or((None, String::new()), |f| {
                    (Some(u16::from(f.code)), f.reason.as_str().to_owned())
                });
                return closed(code, reason);
            }
            Ok(_) => continue,
            Err(e) if waiting(&e) => {
                let _ = socket.flush();
                continue;
            }
            Err(e) => return closed(None, e.to_string()),
        };
        if incoming.send(message).is_err() {
            let _ = socket.close(None);
            let _ = socket.flush();
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_for(connection: &Connection, n: usize) -> Vec<Inbound> {
        let mut got = Vec::new();
        for _ in 0..400 {
            got.extend(connection.poll());
            if got.len() >= n {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        got
    }

    #[test]
    fn a_local_socket_round_trip() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut ws = tungstenite::accept(stream).unwrap();
            ws.send(Message::text("{\"type\":\"hello\"}")).unwrap();
            ws.send(Message::binary(vec![100u8, 0, 0, 0, 0])).unwrap();
            let asked = ws.read().unwrap();
            ws.send(Message::text(format!("echo {}", asked.to_text().unwrap())))
                .unwrap();
            ws.close(Some(CloseFrame {
                code: CloseCode::from(4001),
                reason: "bye".into(),
            }))
            .unwrap();
            while ws.read().is_ok() {}
        });
        let connection = Connection::open(
            &format!("ws://127.0.0.1:{port}/stream/player/listen"),
            || Some("token".into()),
        );
        let first = wait_for(&connection, 3);
        assert!(matches!(first[0], Inbound::Opened));
        assert!(matches!(&first[1], Inbound::Text(t) if t == "{\"type\":\"hello\"}"));
        assert!(matches!(&first[2], Inbound::Binary(b) if b[0] == 100 && b.len() == 5));
        connection.send("join".into());
        let rest = wait_for(&connection, 2);
        assert!(matches!(&rest[0], Inbound::Text(t) if t == "echo join"));
        assert!(
            matches!(&rest[1], Inbound::Closed { code: Some(4001), reason } if reason == "bye")
        );
        server.join().unwrap();
    }

    #[test]
    fn a_refused_connect_reports_its_close() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);
        let connection = Connection::open(&format!("ws://127.0.0.1:{port}/"), || None);
        let got = wait_for(&connection, 1);
        assert!(matches!(&got[0], Inbound::Closed { code: None, .. }));
    }
}
