//! The BeatLeader login as the app uses it: who is logged in (GET /user, the page's currentUser), the login's actions,
//! and what depends on it.

use bsr_shell_core::json::Json;
use serde::Deserialize;
use serde_json::json;

use super::App;
use crate::account::{self, HttpRequest, LoginPhase, Method};
use crate::net::{json, Reply};
use crate::ui::Icon;

/// state.json: a login was kept here, so the credential store is read at start.
const KEPT_KEY: &str = "bsr.login";
const NEEDS_LOGIN: &str =
    "Log in to BeatLeader again: your login is older than what the app now asks of it";

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub(crate) struct AccountPlayer {
    #[serde(deserialize_with = "json::text")]
    pub(crate) id: String,
    #[serde(deserialize_with = "json::string")]
    pub(crate) name: String,
    #[serde(deserialize_with = "json::string")]
    pub(crate) role: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct UserReply {
    #[serde(deserialize_with = "json::opt_object")]
    player: Option<AccountPlayer>,
}

#[derive(Default)]
pub(super) struct AccountState {
    seen: Option<u64>,
    request: Option<u64>,
    /// The logged-in player; None while logged out, unknown or unreachable.
    pub(super) player: Option<AccountPlayer>,
    /// The /user question has its answer (always, logged out).
    pub(super) known: bool,
    needs_login_told: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccountAction {
    LogIn,
    SwitchAccount,
    Cancel,
    LogOut,
    Retry,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccountView {
    pub signed_in: bool,
    pub phase: LoginPhase,
    pub player: Option<(String, String)>,
    /// Logged in, but BeatLeader did not say who.
    pub unanswered: bool,
    /// The stored login lacks a scope BeatLeader now asks for.
    pub needs_login: bool,
    pub message: Option<String>,
}

fn user_url() -> String {
    format!(
        "{}/user",
        bsr_shell_core::sources::api_url("replayer.beatleader.com")
    )
}

impl App {
    pub(super) fn account_start(&mut self) {
        account::remember(self.store.get(KEPT_KEY) == Some(&Json::Bool(true)));
    }

    /// Each frame: a login or logout since the last one asks again who is logged in.
    pub(super) fn account_tick(&mut self) {
        let needs_login = account::needs_login();
        if needs_login != self.account.needs_login_told {
            self.account.needs_login_told = needs_login;
            if needs_login {
                self.event("accountNeedsLogin", json!({}));
                self.notify(NEEDS_LOGIN, Some(Icon::User));
            }
        }
        let generation = account::generation();
        if self.account.seen == Some(generation) {
            return;
        }
        let first = self.account.seen.replace(generation).is_none();
        let signed_in = account::signed_in();
        if (self.store.get(KEPT_KEY) == Some(&Json::Bool(true))) != signed_in {
            self.store.set(KEPT_KEY, Json::Bool(signed_in));
        }
        self.net.forget_answers();
        self.account.player = None;
        self.account.known = !signed_in;
        self.account.request = signed_in.then(|| self.ask_who());
        if signed_in || !first {
            self.event("account", json!({"signedIn": signed_in}));
        }
        if account::take_ended_by_server() {
            self.notify("Logged out: the BeatLeader login ended", Some(Icon::User));
        }
        self.account_user_changed();
        self.playlist_login_changed();
    }

    fn ask_who(&mut self) -> u64 {
        self.net
            .call(HttpRequest::new(Method::Get, user_url(), None))
    }

    pub(super) fn account_reply(&mut self, reply: &Reply) -> bool {
        if self.account.request != Some(reply.id) {
            return false;
        }
        self.account.request = None;
        self.account.known = true;
        self.account.player = reply
            .result
            .as_ref()
            .ok()
            .and_then(|bytes| json::parse::<UserReply>(bytes))
            .and_then(|user| user.player)
            .filter(|p| !p.id.is_empty());
        let id = self.account.player.as_ref().map(|p| p.id.clone());
        self.event("accountUser", json!({"player": id}));
        self.account_user_changed();
        true
    }

    pub(super) fn account_action(&mut self, action: AccountAction) {
        match action {
            AccountAction::LogIn | AccountAction::SwitchAccount => {
                let switch = action == AccountAction::SwitchAccount;
                match account::begin_login(switch) {
                    Ok(url) => {
                        self.event("login", json!({"switchAccount": switch}));
                        crate::platform::open_url(&url);
                    }
                    Err(e) => self.notify(&format!("Login: {e}"), Some(Icon::User)),
                }
            }
            AccountAction::Cancel => account::cancel_login(),
            AccountAction::LogOut => {
                self.event("logout", json!({}));
                account::logout();
            }
            AccountAction::Retry => {
                if account::signed_in() && self.account.request.is_none() {
                    self.account.known = false;
                    self.account.request = Some(self.ask_who());
                }
            }
        }
    }

    /// `beatleader-replays://oauth?...`: the login's redirect.
    pub(super) fn account_link(&mut self, link: &str) -> bool {
        account::finish_app_link(link)
    }

    pub(super) fn account_view(&self) -> AccountView {
        let status = account::login_status();
        let signed_in = account::signed_in();
        AccountView {
            signed_in,
            phase: status.phase,
            player: self
                .account
                .player
                .as_ref()
                .map(|p| (p.name.clone(), p.id.clone())),
            unanswered: signed_in && self.account.known && self.account.player.is_none(),
            needs_login: signed_in && account::needs_login(),
            message: status.message.or_else(|| {
                account::refresh_error()
                    .filter(|_| signed_in)
                    .map(|e| format!("BeatLeader did not renew the login ({e}); it is kept."))
            }),
        }
    }

    /// The logged-in player, once BeatLeader said who it is (the page's currentUser().player).
    pub(super) fn account_player(&self) -> Option<&AccountPlayer> {
        self.account.player.as_ref()
    }

    /// Whatever shows or asks per login follows a login, a logout and the /user answer.
    fn account_user_changed(&mut self) {
        if self.account.known {
            self.random_source_for_login();
        }
        self.hsv_server_login();
        self.reesabers_profile_login();
        self.playlist_continue();
        let name = self.account.player.as_ref().map(|p| p.name.as_str());
        self.player
            .set_local_player_name(name.filter(|n| !n.is_empty()));
    }

    /// BeatLeader answered who is logged in (or nobody is).
    pub(super) fn account_known(&self) -> bool {
        self.account.known
    }
}
