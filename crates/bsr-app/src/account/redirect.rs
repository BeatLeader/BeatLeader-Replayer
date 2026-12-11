use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::integration::deeplink;

const APP_LINK_HOST: &str = "oauth";
pub(crate) const APP_LINK_REDIRECT: &str = "beatleader-replays://oauth";
const LOOPBACK_PATH: &str = "/oauth";
const POLL: Duration = Duration::from_millis(100);
const READ_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_HEAD: usize = 16 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Redirect {
    Code(String),
    /// The website's error and its description (access_denied: the user said no).
    Refused(String, String),
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum RedirectError {
    /// Not this login's state: someone else's request, ignored.
    ForeignState,
    NoCode,
}

/// The redirect's query, checked against this login's state before anything else in it is read.
pub(crate) fn redirect_of(query: &str, state: &str) -> Result<Redirect, RedirectError> {
    let pairs: Vec<(String, String)> = form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect();
    let get = |name: &str| {
        pairs
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    };
    if state.is_empty() || get("state") != Some(state) {
        return Err(RedirectError::ForeignState);
    }
    if let Some(error) = get("error") {
        return Ok(Redirect::Refused(
            error.to_owned(),
            get("error_description").unwrap_or("").to_owned(),
        ));
    }
    get("code")
        .filter(|c| !c.is_empty())
        .map(|c| Redirect::Code(c.to_owned()))
        .ok_or(RedirectError::NoCode)
}

/// `beatleader-replays://oauth?<query>`: the query.
pub(crate) fn app_link_query(link: &str) -> Option<String> {
    let link = link.trim();
    if !deeplink::is_link(link) {
        return None;
    }
    let url = url::Url::parse(link).ok()?;
    let host_is_oauth =
        matches!(url.host(), Some(url::Host::Domain(h)) if h.eq_ignore_ascii_case(APP_LINK_HOST));
    (host_is_oauth && matches!(url.path(), "" | "/")).then(|| url.query().unwrap_or("").to_owned())
}

#[derive(Debug, PartialEq)]
pub(crate) enum WaitEnd {
    Redirect(Redirect),
    Cancelled,
    TimedOut,
    Failed(String),
}

/// The loopback redirect: http://127.0.0.1:<port>/oauth on a port of the system's choosing.
pub(crate) struct Loopback {
    listener: TcpListener,
    port: u16,
}

impl Loopback {
    pub(crate) fn bind() -> Result<Loopback, String> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .map_err(|e| format!("no local port for the login: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("the login's local port: {e}"))?;
        Ok(Loopback { listener, port })
    }

    pub(crate) fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}{LOOPBACK_PATH}", self.port)
    }

    /// Answers each browser request until this login's redirect comes.
    pub(crate) fn wait(&self, state: &str, cancel: &AtomicBool, until: Instant) -> WaitEnd {
        loop {
            if cancel.load(Ordering::Relaxed) {
                return WaitEnd::Cancelled;
            }
            if Instant::now() >= until {
                return WaitEnd::TimedOut;
            }
            match self.listener.accept() {
                Ok((stream, _)) => {
                    if let Some(redirect) = serve(stream, state) {
                        return WaitEnd::Redirect(redirect);
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => std::thread::sleep(POLL),
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return WaitEnd::Failed(format!("the login's local port: {e}")),
            }
        }
    }
}

/// The request's target, or None for anything but a GET.
fn request_target(head: &[u8]) -> Option<String> {
    let mut headers = [httparse::EMPTY_HEADER; 64];
    let mut request = httparse::Request::new(&mut headers);
    match request.parse(head) {
        Ok(httparse::Status::Complete(_)) if request.method == Some("GET") => {
            request.path.map(str::to_owned)
        }
        _ => None,
    }
}

fn read_head(stream: &mut TcpStream) -> Option<Vec<u8>> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(READ_TIMEOUT)).ok()?;
    let mut head = Vec::new();
    let mut chunk = [0u8; 2048];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 || head.len() + n > MAX_HEAD {
            return None;
        }
        head.extend_from_slice(&chunk[..n]);
    }
    Some(head)
}

/// The redirect for this state, else None (the browser is answered either way).
fn serve(mut stream: TcpStream, state: &str) -> Option<Redirect> {
    let target = read_head(&mut stream).and_then(|h| request_target(&h));
    let (path, query) = match target
        .as_deref()
        .map(|t| t.split_once('?').unwrap_or((t, "")))
    {
        Some((path, query)) => (path.to_owned(), query.to_owned()),
        None => {
            respond(&mut stream, "400 Bad Request", PAGE_NOT_LOGIN);
            return None;
        }
    };
    if path != LOOPBACK_PATH {
        respond(&mut stream, "404 Not Found", PAGE_NOT_LOGIN);
        return None;
    }
    match redirect_of(&query, state) {
        Ok(Redirect::Code(code)) => {
            respond(&mut stream, "200 OK", PAGE_RECEIVED);
            Some(Redirect::Code(code))
        }
        Ok(refused) => {
            respond(&mut stream, "200 OK", PAGE_REFUSED);
            Some(refused)
        }
        Err(_) => {
            respond(&mut stream, "400 Bad Request", PAGE_NOT_LOGIN);
            None
        }
    }
}

const PAGE_RECEIVED: &str =
    "Beat Saber Replayer got your login. You can close this tab and go back to the app.";
const PAGE_REFUSED: &str =
    "The login was not given to Beat Saber Replayer. You can close this tab.";
const PAGE_NOT_LOGIN: &str = "This is not the login Beat Saber Replayer is waiting for.";

fn respond(stream: &mut TcpStream, status: &str, text: &str) {
    let page = format!("<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>Beat Saber Replayer</title></head><body style=\"font:16px system-ui,sans-serif;background:#0c0b14;color:#eee;display:flex;align-items:center;justify-content:center;height:90vh\"><p>{text}</p></body></html>");
    let reply = format!("HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{page}", page.len());
    let _ = stream.write_all(reply.as_bytes());
    let _ = stream.flush();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_is_checked_first() {
        assert_eq!(
            redirect_of("code=abc&state=s1", "s1"),
            Ok(Redirect::Code("abc".into()))
        );
        assert_eq!(
            redirect_of("code=abc&state=s2", "s1"),
            Err(RedirectError::ForeignState)
        );
        assert_eq!(
            redirect_of("code=abc", "s1"),
            Err(RedirectError::ForeignState)
        );
        assert_eq!(
            redirect_of("code=abc&state=", ""),
            Err(RedirectError::ForeignState)
        );
        assert_eq!(
            redirect_of("error=access_denied&state=s2", "s1"),
            Err(RedirectError::ForeignState)
        );
        assert_eq!(
            redirect_of(
                "error=access_denied&error_description=The+user+said+no&state=s1",
                "s1"
            ),
            Ok(Redirect::Refused(
                "access_denied".into(),
                "The user said no".into()
            ))
        );
        assert_eq!(
            redirect_of("state=s1&code=", "s1"),
            Err(RedirectError::NoCode)
        );
        assert_eq!(
            redirect_of("state=a%2Fb&code=c%3D1", "a/b"),
            Ok(Redirect::Code("c=1".into()))
        );
    }

    #[test]
    fn reads_the_app_link_redirect() {
        assert_eq!(
            app_link_query("beatleader-replays://oauth?code=c&state=s").as_deref(),
            Some("code=c&state=s")
        );
        assert_eq!(
            app_link_query("BeatLeader-Replays://OAUTH/?state=s").as_deref(),
            Some("state=s")
        );
        assert_eq!(app_link_query("beatleader-replays://open?scoreId=1"), None);
        assert_eq!(app_link_query("beatleader-replays://oauth/x?code=c"), None);
        assert_eq!(app_link_query("https://oauth?code=c"), None);
    }

    #[test]
    fn reads_request_targets() {
        assert_eq!(
            request_target(b"GET /oauth?code=c&state=s HTTP/1.1\r\nHost: 127.0.0.1:1\r\n\r\n")
                .as_deref(),
            Some("/oauth?code=c&state=s")
        );
        assert_eq!(request_target(b"POST /oauth HTTP/1.1\r\n\r\n"), None);
        assert_eq!(request_target(b"GET /oauth HTTP/1.1\r\n"), None);
    }

    fn browser(port: u16, target: &str) -> String {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        write!(stream, "GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n").unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        reply
    }

    #[test]
    fn the_loopback_waits_for_its_own_redirect() {
        let loopback = Loopback::bind().unwrap();
        let uri = loopback.redirect_uri();
        assert!(
            uri.starts_with("http://127.0.0.1:") && uri.ends_with("/oauth"),
            "{uri}"
        );
        let port = loopback.port;
        let visits = std::thread::spawn(move || {
            [
                browser(port, "/favicon.ico"),
                browser(port, "/oauth?code=x&state=other"),
                browser(port, "/oauth?code=the-code&state=mine"),
            ]
        });
        let cancel = AtomicBool::new(false);
        let end = loopback.wait("mine", &cancel, Instant::now() + Duration::from_secs(20));
        assert_eq!(end, WaitEnd::Redirect(Redirect::Code("the-code".into())));
        let [favicon, foreign, own] = visits.join().unwrap();
        assert!(favicon.starts_with("HTTP/1.1 404"), "{favicon}");
        assert!(foreign.starts_with("HTTP/1.1 400"), "{foreign}");
        assert!(
            own.starts_with("HTTP/1.1 200") && own.contains(PAGE_RECEIVED),
            "{own}"
        );
    }

    #[test]
    fn the_loopback_stops_when_cancelled() {
        let loopback = Loopback::bind().unwrap();
        let cancel = AtomicBool::new(true);
        assert_eq!(
            loopback.wait("s", &cancel, Instant::now() + Duration::from_secs(20)),
            WaitEnd::Cancelled
        );
        let cancel = AtomicBool::new(false);
        assert_eq!(
            loopback.wait("s", &cancel, Instant::now()),
            WaitEnd::TimedOut
        );
    }
}
