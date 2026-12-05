use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::http::{HttpRequest, HttpResponse, Transport};
use super::oauth::{self, OAuthError, TokenSet};

/// An access token is renewed this long before it expires.
const RENEW_MARGIN: Duration = Duration::from_secs(60);
const INVALID_TOKEN: &str = "invalid_token";
const INSUFFICIENT_SCOPE: &str = "insufficient_scope";

/// Where the refresh token survives the app.
pub(crate) trait SecretStore: Send + Sync {
    fn load(&self) -> Result<Option<String>, String>;
    fn save(&self, secret: &str) -> Result<(), String>;
    fn delete(&self) -> Result<(), String>;
}

struct AccessToken {
    value: String,
    renew_at: Instant,
}

#[derive(Default)]
struct Tokens {
    refresh: Option<String>,
    access: Option<AccessToken>,
    /// The store was read (once, on the first use).
    restored: bool,
}

/// The login's tokens. Calls that need a token may block on a refresh: never call them from the main thread.
pub(crate) struct Session<S> {
    store: S,
    tokens: Mutex<Tokens>,
    /// A login was kept from an earlier run: the store is worth reading.
    remembered: AtomicBool,
    signed_in: AtomicBool,
    generation: AtomicU64,
    /// The website ended the login (invalid_grant on a refresh).
    ended_by_server: AtomicBool,
    needs_login: AtomicBool,
    refresh_error: Mutex<Option<String>>,
}

impl<S: SecretStore> Session<S> {
    pub(crate) fn new(store: S) -> Session<S> {
        Session {
            store,
            tokens: Mutex::new(Tokens::default()),
            remembered: AtomicBool::new(false),
            signed_in: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            ended_by_server: AtomicBool::new(false),
            needs_login: AtomicBool::new(false),
            refresh_error: Mutex::new(None),
        }
    }

    pub(crate) fn remember(&self, remembered: bool) {
        self.remembered.store(remembered, Ordering::Relaxed);
        self.signed_in.store(remembered, Ordering::Relaxed);
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn signed_in(&self) -> bool {
        self.signed_in.load(Ordering::Relaxed)
    }

    /// Changes at each login and logout.
    pub(crate) fn generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    pub(crate) fn take_ended_by_server(&self) -> bool {
        self.ended_by_server.swap(false, Ordering::Relaxed)
    }

    fn lock(&self) -> MutexGuard<'_, Tokens> {
        let mut tokens = self.tokens.lock().unwrap_or_else(|e| e.into_inner());
        if !tokens.restored {
            tokens.restored = true;
            if self.remembered.load(Ordering::Relaxed) {
                match self.store.load() {
                    Ok(secret) => tokens.refresh = secret.filter(|s| !s.is_empty()),
                    Err(e) => eprintln!("login: the credential store: {e}"),
                }
                if tokens.refresh.is_none() {
                    self.set_signed_in(false);
                }
            }
        }
        tokens
    }

    fn set_signed_in(&self, on: bool) {
        self.signed_in.store(on, Ordering::Relaxed);
        self.generation.fetch_add(1, Ordering::Relaxed);
    }

    /// Err: the login works for this run, but the store refused it.
    pub(crate) fn sign_in(&self, set: TokenSet) -> Result<(), String> {
        let mut tokens = self.lock();
        let stored = match &set.refresh_token {
            Some(refresh) => self.store.save(refresh),
            None => Err("no refresh token in the answer".to_owned()),
        };
        tokens.refresh = set.refresh_token.clone();
        tokens.access = Some(access_of(&set));
        self.ended_by_server.store(false, Ordering::Relaxed);
        self.needs_login.store(false, Ordering::Relaxed);
        self.set_refresh_error(None);
        self.set_signed_in(true);
        stored
    }

    /// Logged out for the app at once; `sign_out` drops the tokens.
    pub(crate) fn leave(&self) {
        self.set_signed_in(false);
    }

    /// The refresh token to revoke, if there was one.
    pub(crate) fn sign_out(&self) -> Option<String> {
        let mut tokens = self.lock();
        tokens.access = None;
        let refresh = tokens.refresh.take();
        if let Err(e) = self.store.delete() {
            eprintln!("login: the credential store: {e}");
        }
        self.needs_login.store(false, Ordering::Relaxed);
        self.set_refresh_error(None);
        self.set_signed_in(false);
        refresh
    }

    /// None: logged out, or no token could be had now (offline).
    pub(crate) fn access_token(&self, transport: &dyn Transport) -> Option<String> {
        let mut tokens = self.lock();
        if let Some(access) = tokens
            .access
            .as_ref()
            .filter(|a| a.renew_at > Instant::now())
        {
            return Some(access.value.clone());
        }
        self.refresh(transport, &mut tokens)
    }

    /// The request with the access token when there is one. A rejected token (401 invalid_token: the endpoint did
    /// not run) refreshes once and retries once; any other 401 is a permission answer for the caller. A token without
    /// a scope the endpoint needs (403 insufficient_scope) asks for a new login.
    pub(crate) fn send(
        &self,
        transport: &dyn Transport,
        request: &HttpRequest,
    ) -> Result<HttpResponse, String> {
        let token = self.access_token(transport);
        let mut request = request.clone();
        request.bearer = token.clone();
        let response = transport.send(&request)?;
        let Some(sent) = token else {
            return Ok(response);
        };
        let rejected = match (response.status, response.bearer_error().as_deref()) {
            (401, Some(INVALID_TOKEN)) => true,
            (403, Some(INSUFFICIENT_SCOPE)) => {
                self.needs_login.store(true, Ordering::Relaxed);
                false
            }
            _ => false,
        };
        if !rejected {
            return Ok(response);
        }
        let Some(fresh) = self.renew_after_rejection(transport, &sent) else {
            return Ok(response);
        };
        request.bearer = Some(fresh);
        transport.send(&request)
    }

    /// A call was refused for a scope the stored login lacks: it predates the scope.
    pub(crate) fn needs_login(&self) -> bool {
        self.needs_login.load(Ordering::Relaxed)
    }

    /// Why the last refresh failed while the login was kept (BeatLeader's error, not the network's).
    pub(crate) fn refresh_error(&self) -> Option<String> {
        self.refresh_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn set_refresh_error(&self, error: Option<String>) {
        *self.refresh_error.lock().unwrap_or_else(|e| e.into_inner()) = error;
    }

    /// Another thread may have renewed it meanwhile: then that token, without another refresh.
    fn renew_after_rejection(&self, transport: &dyn Transport, rejected: &str) -> Option<String> {
        let mut tokens = self.lock();
        if let Some(access) = tokens
            .access
            .as_ref()
            .filter(|a| a.value != rejected && a.renew_at > Instant::now())
        {
            return Some(access.value.clone());
        }
        tokens.access = None;
        self.refresh(transport, &mut tokens)
    }

    fn refresh(&self, transport: &dyn Transport, tokens: &mut Tokens) -> Option<String> {
        let refresh = tokens.refresh.clone()?;
        let response = match transport.send(&oauth::refresh_request(&refresh)) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("login: the token refresh: {e}");
                return None;
            }
        };
        match oauth::token_result(&response) {
            Ok(set) => {
                if let Some(next) = &set.refresh_token {
                    if let Err(e) = self.store.save(next) {
                        eprintln!("login: the credential store: {e}");
                    }
                    tokens.refresh = Some(next.clone());
                }
                let access = access_of(&set);
                let value = access.value.clone();
                tokens.access = Some(access);
                self.set_refresh_error(None);
                Some(value)
            }
            Err(OAuthError::InvalidGrant(why)) => {
                eprintln!("login: ended by BeatLeader ({why})");
                tokens.refresh = None;
                tokens.access = None;
                if let Err(e) = self.store.delete() {
                    eprintln!("login: the credential store: {e}");
                }
                self.set_refresh_error(None);
                self.needs_login.store(false, Ordering::Relaxed);
                self.ended_by_server.store(true, Ordering::Relaxed);
                self.set_signed_in(false);
                None
            }
            Err(e) => {
                eprintln!("login: the token refresh: {e}");
                self.set_refresh_error(Some(e.to_string()));
                None
            }
        }
    }

    #[cfg(test)]
    fn expire_access(&self) {
        if let Some(access) = self.lock().access.as_mut() {
            access.renew_at = Instant::now();
        }
    }
}

fn access_of(set: &TokenSet) -> AccessToken {
    AccessToken {
        value: set.access_token.clone(),
        renew_at: Instant::now() + set.expires_in.saturating_sub(RENEW_MARGIN),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::super::http::Method;
    use super::*;

    #[derive(Default)]
    struct FakeTransport {
        replies: Mutex<VecDeque<Result<HttpResponse, String>>>,
        sent: Mutex<Vec<HttpRequest>>,
    }

    impl FakeTransport {
        fn answering(replies: Vec<Result<HttpResponse, String>>) -> FakeTransport {
            FakeTransport {
                replies: Mutex::new(replies.into()),
                sent: Mutex::new(Vec::new()),
            }
        }

        fn sent(&self) -> Vec<HttpRequest> {
            std::mem::take(&mut *self.sent.lock().unwrap())
        }
    }

    impl Transport for FakeTransport {
        fn send(&self, request: &HttpRequest) -> Result<HttpResponse, String> {
            self.sent.lock().unwrap().push(request.clone());
            self.replies
                .lock()
                .unwrap()
                .pop_front()
                .expect("an answer for every request")
        }
    }

    #[derive(Default)]
    struct MemoryStore {
        secret: Mutex<Option<String>>,
    }

    impl SecretStore for MemoryStore {
        fn load(&self) -> Result<Option<String>, String> {
            Ok(self.secret.lock().unwrap().clone())
        }
        fn save(&self, secret: &str) -> Result<(), String> {
            *self.secret.lock().unwrap() = Some(secret.to_owned());
            Ok(())
        }
        fn delete(&self) -> Result<(), String> {
            *self.secret.lock().unwrap() = None;
            Ok(())
        }
    }

    fn status(status: u16, body: &str) -> Result<HttpResponse, String> {
        Ok(HttpResponse {
            status,
            body: body.as_bytes().to_vec(),
            ..Default::default()
        })
    }

    /// A Bearer challenge's answer: 401 invalid_token, 403 insufficient_scope.
    fn challenge(status: u16, error: &str, body: &str) -> Result<HttpResponse, String> {
        Ok(HttpResponse {
            status,
            body: body.as_bytes().to_vec(),
            challenges: vec![format!(
                r#"Bearer error="{error}", error_description="refused""#
            )],
        })
    }

    fn signed_in(access: &str, refresh: &str) -> Session<MemoryStore> {
        let session = remembered(refresh);
        session
            .sign_in(oauth::token_result(&tokens(access, refresh).unwrap()).unwrap())
            .unwrap();
        session
    }

    fn tokens(access: &str, refresh: &str) -> Result<HttpResponse, String> {
        status(
            200,
            &format!(
                r#"{{"access_token":"{access}","token_type":"Bearer","expires_in":3600,"refresh_token":"{refresh}","scope":"profile account offline_access"}}"#
            ),
        )
    }

    fn form(request: &HttpRequest) -> String {
        String::from_utf8(request.body.clone().unwrap().bytes).unwrap()
    }

    fn get_user() -> HttpRequest {
        HttpRequest::new(Method::Get, "https://api.beatleader.com/user", None)
    }

    fn remembered(secret: &str) -> Session<MemoryStore> {
        let session = Session::new(MemoryStore::default());
        session.store.save(secret).unwrap();
        session.remember(true);
        session
    }

    fn stored(session: &Session<MemoryStore>) -> Option<String> {
        session.store.load().unwrap()
    }

    #[test]
    fn refresh_rotates_and_stores_each_new_token() {
        let session = remembered("r1");
        let transport = FakeTransport::answering(vec![tokens("a1", "r2"), status(200, "{}")]);
        assert_eq!(session.send(&transport, &get_user()).unwrap().status, 200);
        let sent = transport.sent();
        assert_eq!(sent.len(), 2);
        assert_eq!(
            form(&sent[0]),
            "grant_type=refresh_token&refresh_token=r1&client_id=beatleader-replays"
        );
        assert_eq!(sent[1].bearer.as_deref(), Some("a1"));
        assert_eq!(stored(&session).as_deref(), Some("r2"));

        let transport = FakeTransport::answering(vec![status(200, "{}")]);
        session.send(&transport, &get_user()).unwrap();
        let sent = transport.sent();
        assert_eq!(sent.len(), 1, "a live token needs no refresh");
        assert_eq!(sent[0].bearer.as_deref(), Some("a1"));

        session.expire_access();
        let transport = FakeTransport::answering(vec![tokens("a3", "r3"), status(200, "{}")]);
        session.send(&transport, &get_user()).unwrap();
        let sent = transport.sent();
        assert!(
            form(&sent[0]).contains("refresh_token=r2"),
            "the rotated one"
        );
        assert_eq!(sent[1].bearer.as_deref(), Some("a3"));
        assert_eq!(stored(&session).as_deref(), Some("r3"));
        assert!(session.signed_in());
    }

    #[test]
    fn an_invalid_token_401_refreshes_once_and_retries_once() {
        let session = signed_in("a1", "r1");
        let transport = FakeTransport::answering(vec![
            challenge(401, "invalid_token", ""),
            tokens("a2", "r2"),
            status(200, "{}"),
        ]);
        assert_eq!(session.send(&transport, &get_user()).unwrap().status, 200);
        let sent = transport.sent();
        assert_eq!(sent.len(), 3);
        assert_eq!(sent[0].bearer.as_deref(), Some("a1"));
        assert_eq!(sent[1].url, "https://api.beatleader.com/oauth2/token");
        assert_eq!(sent[2].bearer.as_deref(), Some("a2"));

        let transport = FakeTransport::answering(vec![
            challenge(401, "invalid_token", ""),
            tokens("a3", "r3"),
            challenge(401, "invalid_token", "still no"),
        ]);
        let response = session.send(&transport, &get_user()).unwrap();
        assert_eq!(
            (response.status, response.body),
            (401, b"still no".to_vec())
        );
        assert_eq!(transport.sent().len(), 3, "one refresh, one retry");
        assert!(session.signed_in());
        assert_eq!(stored(&session).as_deref(), Some("r3"));
    }

    #[test]
    fn a_plain_401_is_the_callers() {
        let session = signed_in("a1", "r1");
        let transport = FakeTransport::answering(vec![
            status(401, "not your playlist"),
            challenge(401, "invalid_request", ""),
        ]);
        for _ in 0..2 {
            assert_eq!(session.send(&transport, &get_user()).unwrap().status, 401);
        }
        let sent = transport.sent();
        assert_eq!(sent.len(), 2, "no refresh");
        assert!(sent.iter().all(|r| r.bearer.as_deref() == Some("a1")));
        assert!(session.signed_in() && !session.needs_login());
    }

    #[test]
    fn insufficient_scope_asks_for_a_new_login() {
        let session = signed_in("a1", "r1");
        let transport = FakeTransport::answering(vec![challenge(403, "insufficient_scope", "")]);
        assert_eq!(session.send(&transport, &get_user()).unwrap().status, 403);
        assert_eq!(transport.sent().len(), 1, "no refresh");
        assert!(session.needs_login());
        assert!(session.signed_in());
        session
            .sign_in(oauth::token_result(&tokens("a2", "r2").unwrap()).unwrap())
            .unwrap();
        assert!(!session.needs_login());
    }

    #[test]
    fn a_refused_refresh_keeps_the_login_and_says_why() {
        let session = signed_in("a1", "r1");
        let transport = FakeTransport::answering(vec![
            challenge(401, "invalid_token", ""),
            status(
                400,
                r#"{"error":"invalid_client","error_description":"Unknown client.","error_uri":"https://example.com"}"#,
            ),
        ]);
        assert_eq!(session.send(&transport, &get_user()).unwrap().status, 401);
        assert_eq!(transport.sent().len(), 2);
        assert!(session.signed_in());
        assert_eq!(stored(&session).as_deref(), Some("r1"));
        assert_eq!(
            session.refresh_error().as_deref(),
            Some("400 invalid_client: Unknown client.")
        );
        let transport = FakeTransport::answering(vec![tokens("a2", "r2"), status(200, "{}")]);
        assert_eq!(session.send(&transport, &get_user()).unwrap().status, 200);
        assert_eq!(session.refresh_error(), None);
    }

    #[test]
    fn invalid_grant_logs_out() {
        let session = signed_in("a1", "r1");
        let before = session.generation();
        let transport = FakeTransport::answering(vec![
            challenge(401, "invalid_token", ""),
            status(400, r#"{"error":"invalid_grant"}"#),
        ]);
        assert_eq!(session.send(&transport, &get_user()).unwrap().status, 401);
        assert_eq!(transport.sent().len(), 2);
        assert!(!session.signed_in());
        assert!(session.generation() > before);
        assert_eq!(stored(&session), None);
        assert!(session.take_ended_by_server());
        assert!(!session.take_ended_by_server());

        let transport = FakeTransport::answering(vec![status(200, "{}")]);
        session.send(&transport, &get_user()).unwrap();
        let sent = transport.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].bearer, None);
    }

    #[test]
    fn a_failed_refresh_keeps_the_login() {
        let session = remembered("r1");
        let transport = FakeTransport::answering(vec![
            Err("offline".into()),
            status(200, "{}"),
            status(503, "down"),
            status(200, "{}"),
        ]);
        assert_eq!(session.send(&transport, &get_user()).unwrap().status, 200);
        assert_eq!(session.send(&transport, &get_user()).unwrap().status, 200);
        let sent = transport.sent();
        assert_eq!(sent.len(), 4);
        assert!(sent[1].bearer.is_none() && sent[3].bearer.is_none());
        assert!(session.signed_in());
        assert_eq!(stored(&session).as_deref(), Some("r1"));
    }

    #[test]
    fn a_token_renewed_meanwhile_is_reused() {
        let session = signed_in("a2", "r2");
        let transport = FakeTransport::default();
        assert_eq!(
            session.renew_after_rejection(&transport, "a1").as_deref(),
            Some("a2")
        );
        assert!(transport.sent().is_empty());
    }

    #[test]
    fn logged_out_calls_carry_no_token() {
        let session = Session::new(MemoryStore::default());
        session.remember(false);
        let transport = FakeTransport::answering(vec![status(401, "")]);
        assert_eq!(session.send(&transport, &get_user()).unwrap().status, 401);
        let sent = transport.sent();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].bearer, None);
        assert_eq!(session.access_token(&transport), None);
    }

    #[test]
    fn a_remembered_login_missing_from_the_store_is_logged_out() {
        let session = Session::new(MemoryStore::default());
        session.remember(true);
        assert!(session.signed_in());
        assert_eq!(session.access_token(&FakeTransport::default()), None);
        assert!(!session.signed_in());
    }

    #[test]
    fn sign_out_hands_back_the_refresh_token() {
        let session = remembered("r1");
        assert_eq!(session.sign_out().as_deref(), Some("r1"));
        assert!(!session.signed_in());
        assert_eq!(stored(&session), None);
        assert_eq!(session.sign_out(), None);
    }
}
