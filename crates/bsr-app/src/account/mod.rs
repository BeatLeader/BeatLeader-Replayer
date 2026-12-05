//! BeatLeader's login: OAuth 2's authorization code with PKCE in the system browser; the refresh token lives in the
//! system's credential store, the access token in memory.

use std::sync::OnceLock;

mod bearer;
mod http;
mod login;
mod oauth;
mod pkce;
mod redirect;
mod session;

pub(crate) use bearer::takes_bearer;
pub(crate) use http::{Body, HttpRequest, HttpResponse, Method, Transport};
pub(crate) use login::{begin_login, cancel_login, finish_app_link, login_status, LoginPhase};

use crate::net::AgentTransport;
use session::{SecretStore, Session};

struct SystemStore;

impl SecretStore for SystemStore {
    fn load(&self) -> Result<Option<String>, String> {
        crate::platform::load_login_secret()
    }

    fn save(&self, secret: &str) -> Result<(), String> {
        crate::platform::save_login_secret(secret)
    }

    fn delete(&self) -> Result<(), String> {
        crate::platform::delete_login_secret()
    }
}

fn session() -> &'static Session<SystemStore> {
    static SESSION: OnceLock<Session<SystemStore>> = OnceLock::new();
    SESSION.get_or_init(|| Session::new(SystemStore))
}

fn transport() -> &'static AgentTransport {
    static TRANSPORT: OnceLock<AgentTransport> = OnceLock::new();
    TRANSPORT.get_or_init(AgentTransport::new)
}

/// The access token for BeatLeader's API, renewed when it is due; None when logged out or when no token can be had
/// now. Blocks while a refresh runs: call it off the main thread.
pub(crate) fn access_token() -> Option<String> {
    session().access_token(transport())
}

/// The request through `transport`, with the access token only where BeatLeader takes it.
pub(crate) fn send(
    transport: &dyn Transport,
    request: &HttpRequest,
) -> Result<HttpResponse, String> {
    if takes_bearer(request.method, &request.url) {
        session().send(transport, request)
    } else {
        transport.send(request)
    }
}

/// At start: an earlier run kept a login. The credential store is read only then.
pub(crate) fn remember(kept: bool) {
    session().remember(kept);
}

pub(crate) fn signed_in() -> bool {
    session().signed_in()
}

/// Changes at each login and logout.
pub(crate) fn generation() -> u64 {
    session().generation()
}

/// BeatLeader refused a call for a scope the stored login lacks: a new login is needed.
pub(crate) fn needs_login() -> bool {
    session().needs_login()
}

/// Why the last token refresh failed while the login was kept.
pub(crate) fn refresh_error() -> Option<String> {
    session().refresh_error()
}

/// The website ended the login since the last call.
pub(crate) fn take_ended_by_server() -> bool {
    session().take_ended_by_server()
}

/// Forgets the tokens and revokes the refresh token, on a thread.
pub(crate) fn logout() {
    cancel_login();
    session().leave();
    let spawned = std::thread::Builder::new().name("logout".into()).spawn(|| {
        let Some(refresh) = session().sign_out() else {
            return;
        };
        match transport().send(&oauth::revoke_request(&refresh)) {
            Ok(r) if r.is_success() => {}
            Ok(r) => eprintln!("logout: the revoke answered {}", r.status),
            Err(e) => eprintln!("logout: the revoke: {e}"),
        }
    });
    if let Err(e) = spawned {
        eprintln!("logout: {e}");
    }
}
