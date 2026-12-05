use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::oauth::{self, Authorization};
use super::pkce::{new_state, Pkce};
use super::redirect::{self, Loopback, Redirect, WaitEnd, APP_LINK_REDIRECT};
use super::{session, transport, Transport};
use crate::platform::{LoginRedirect, TRAITS};

const BROWSER_WAIT: Duration = Duration::from_secs(10 * 60);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum LoginPhase {
    #[default]
    Idle,
    /// The authorize page is open in the browser.
    Browser,
    /// The code is being traded for tokens.
    Exchanging,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct LoginStatus {
    pub(crate) phase: LoginPhase,
    /// How the last login ended, when it did not simply succeed.
    pub(crate) message: Option<String>,
}

struct Waiting {
    state: String,
    verifier: String,
    redirect_uri: String,
    cancel: Arc<AtomicBool>,
}

static STATUS: Mutex<LoginStatus> = Mutex::new(LoginStatus {
    phase: LoginPhase::Idle,
    message: None,
});
/// The app-link login waiting for its redirect.
static WAITING: Mutex<Option<Waiting>> = Mutex::new(None);
static CANCEL: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn set_status(phase: LoginPhase, message: Option<String>) {
    *lock(&STATUS) = LoginStatus { phase, message };
}

pub(crate) fn login_status() -> LoginStatus {
    lock(&STATUS).clone()
}

/// The authorize page's URL, for the system browser.
pub(crate) fn begin_login(switch_account: bool) -> Result<String, String> {
    cancel_login();
    let pkce = Pkce::new()?;
    let state = new_state()?;
    let (redirect_uri, loopback) = match TRAITS.login_redirect {
        LoginRedirect::Loopback => {
            let loopback = Loopback::bind()?;
            (loopback.redirect_uri(), Some(loopback))
        }
        LoginRedirect::AppLink => (APP_LINK_REDIRECT.to_owned(), None),
    };
    let url = Authorization {
        redirect_uri: &redirect_uri,
        state: &state,
        challenge: &pkce.challenge,
        switch_account,
    }
    .url();
    let cancel = Arc::new(AtomicBool::new(false));
    *lock(&CANCEL) = Some(cancel.clone());
    let waiting = Waiting {
        state,
        verifier: pkce.verifier,
        redirect_uri,
        cancel,
    };
    set_status(LoginPhase::Browser, None);
    match loopback {
        Some(loopback) => {
            std::thread::Builder::new()
                .name("login".into())
                .spawn(move || wait_on_loopback(loopback, waiting))
                .map_err(|e| format!("the login's thread: {e}"))?;
        }
        None => *lock(&WAITING) = Some(waiting),
    }
    Ok(url)
}

pub(crate) fn cancel_login() {
    if let Some(cancel) = lock(&CANCEL).take() {
        cancel.store(true, Ordering::Relaxed);
    }
    *lock(&WAITING) = None;
    let mut status = lock(&STATUS);
    if status.phase == LoginPhase::Browser {
        *status = LoginStatus::default();
    }
}

/// True when the link is the login's redirect (taken here, whether or not a login waits for it).
pub(crate) fn finish_app_link(link: &str) -> bool {
    let Some(query) = redirect::app_link_query(link) else {
        return false;
    };
    let found = {
        let mut waiting = lock(&WAITING);
        let redirect = waiting
            .as_ref()
            .and_then(|w| redirect::redirect_of(&query, &w.state).ok());
        redirect.and_then(|r| waiting.take().map(|w| (w, r)))
    };
    match found {
        Some((waiting, redirect)) => {
            let spawned = std::thread::Builder::new()
                .name("login".into())
                .spawn(move || redirected(waiting, redirect));
            if let Err(e) = spawned {
                set_status(LoginPhase::Idle, Some(format!("The login failed: {e}")));
            }
        }
        None => eprintln!("login: a redirect no login waits for"),
    }
    true
}

fn wait_on_loopback(loopback: Loopback, waiting: Waiting) {
    let end = loopback.wait(
        &waiting.state,
        &waiting.cancel,
        Instant::now() + BROWSER_WAIT,
    );
    drop(loopback);
    match end {
        WaitEnd::Redirect(redirect) => redirected(waiting, redirect),
        WaitEnd::Cancelled => {}
        WaitEnd::TimedOut => set_status(
            LoginPhase::Idle,
            Some("The login timed out: nothing came back from the browser.".into()),
        ),
        WaitEnd::Failed(e) => set_status(LoginPhase::Idle, Some(format!("The login failed: {e}"))),
    }
}

fn refused_text(error: &str, description: &str) -> String {
    match (error, description) {
        ("access_denied", _) => "The login was declined on BeatLeader.".to_owned(),
        (_, "") => format!("BeatLeader refused the login ({error})."),
        _ => format!("BeatLeader refused the login ({error}: {description})."),
    }
}

fn redirected(waiting: Waiting, redirect: Redirect) {
    let code = match redirect {
        Redirect::Code(code) => code,
        Redirect::Refused(error, description) => {
            set_status(LoginPhase::Idle, Some(refused_text(&error, &description)));
            return;
        }
    };
    if waiting.cancel.load(Ordering::Relaxed) {
        return;
    }
    set_status(LoginPhase::Exchanging, None);
    let request = oauth::exchange_request(&code, &waiting.redirect_uri, &waiting.verifier);
    let message = match transport().send(&request) {
        Err(e) => Some(format!("The login failed: {e}")),
        Ok(response) => match oauth::token_result(&response) {
            Ok(set) => session()
                .sign_in(set)
                .err()
                .map(|e| format!("Logged in for this run only: {e}")),
            Err(e) => Some(format!("BeatLeader refused the login ({e}).")),
        },
    };
    set_status(LoginPhase::Idle, message);
}
