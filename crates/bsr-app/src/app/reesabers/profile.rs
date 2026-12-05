//! The viewer's setup in their BeatLeader profile: GET / PUT / DELETE /user/reesabers.

use bsr_shell_core::json::{self as shell_json, Json};
use bsr_shell_reesabers::{self as rs, Setup};
use serde_json::json;

use crate::account::{Body, HttpRequest, Method};
use crate::app::App;
use crate::net::Reply;

#[derive(Clone, Debug, PartialEq)]
pub enum ProfileSetup {
    Unread,
    None,
    Setup { setup: Box<Setup>, shown: bool },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum ProfileUser {
    /// Logged in, BeatLeader has not said who yet.
    #[default]
    Checking,
    LoggedOut,
    LoggedIn {
        supporter: bool,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfileView {
    pub user: ProfileUser,
    /// None while it loads.
    pub setup: Option<ProfileSetup>,
}

enum Call {
    Load,
    Save,
    Remove,
}

#[derive(Default)]
pub(super) struct Profile {
    setup: Option<ProfileSetup>,
    /// BeatLeader answered 401: logged out for this section.
    refused: bool,
    calls: Vec<(u64, Call)>,
}

fn reply_json(reply: &Reply) -> Option<Json> {
    let bytes = reply.result.as_ref().ok()?;
    shell_json::parse(&String::from_utf8_lossy(bytes)).ok()
}

impl App {
    fn reesabers_profile_call(&mut self, method: Method, body: Option<Body>, call: Call) {
        let url = format!("{}/user/reesabers", self.reesabers.api);
        let id = self.net.call(HttpRequest::new(method, url, body));
        self.reesabers.profile.calls.push((id, call));
    }

    /// A login, a logout: the profile's setup again.
    pub(in crate::app) fn reesabers_profile_login(&mut self) {
        self.reesabers.profile = Profile::default();
        if self.account_player().is_some() {
            self.reesabers_profile_call(Method::Get, None, Call::Load);
        }
        self.reesabers.serial += 1;
    }

    pub(super) fn reesabers_profile_view(&self) -> ProfileView {
        let user = match self.account_player() {
            _ if self.reesabers.profile.refused => ProfileUser::LoggedOut,
            Some(player) => ProfileUser::LoggedIn {
                supporter: bsr_shell_play::settings_apply::has_profile_role(&player.role),
            },
            None if self.account_known() => ProfileUser::LoggedOut,
            None => ProfileUser::Checking,
        };
        ProfileView {
            user,
            setup: self.reesabers.profile.setup.clone(),
        }
    }

    pub(super) fn reesabers_profile_save(&mut self) {
        let mine = self.reesabers_mine().to_json().stringify();
        self.reesabers_say("Saving...", false);
        self.reesabers_profile_call(Method::Put, Some(Body::json(mine)), Call::Save);
    }

    pub(super) fn reesabers_profile_load(&mut self) {
        if let Some(ProfileSetup::Setup { setup, .. }) = self.reesabers.profile.setup.clone() {
            self.reesabers_keep(&setup);
        }
    }

    pub(super) fn reesabers_profile_remove(&mut self) {
        self.reesabers_profile_call(Method::Delete, None, Call::Remove);
    }

    /// The setup the answer carries; its presets are remembered.
    fn reesabers_profile_of(&mut self, body: &Json) -> ProfileSetup {
        for preset in body.get("presets").and_then(Json::as_array).unwrap_or(&[]) {
            self.reesabers_remember(preset, None);
        }
        ProfileSetup::Setup {
            setup: Box::new(Setup::normalize(body.get("setup"))),
            shown: body.get("shown") != Some(&Json::Bool(false)),
        }
    }

    pub(in crate::app) fn reesabers_profile_reply(&mut self, reply: &Reply) -> bool {
        let calls = &mut self.reesabers.profile.calls;
        let Some(k) = calls.iter().position(|(r, _)| *r == reply.id) else {
            return false;
        };
        let (_, call) = calls.remove(k);
        let status = reply.status;
        let body = reply_json(reply);
        let error_text = || {
            reply.result.as_ref().err().map_or_else(String::new, |f| {
                String::from_utf8_lossy(&f.body).to_string()
            })
        };
        match call {
            Call::Load => match (status, body) {
                (Some(200), Some(body)) => {
                    let setup = self.reesabers_profile_of(&body);
                    self.reesabers.profile.setup = Some(setup);
                }
                (Some(401), _) => self.reesabers.profile.refused = true,
                (Some(_), _) => self.reesabers.profile.setup = Some(ProfileSetup::None),
                (None, _) => self.reesabers.profile.setup = Some(ProfileSetup::Unread),
            },
            Call::Save => match (status, body) {
                (Some(200), Some(body)) => {
                    let setup = self.reesabers_profile_of(&body);
                    let shown = matches!(setup, ProfileSetup::Setup { shown: true, .. });
                    if let ProfileSetup::Setup { setup, .. } = &setup {
                        self.reesabers_save_mine(setup);
                    }
                    self.reesabers.profile.setup = Some(setup);
                    self.reesabers_say(
                        if shown {
                            "Saved to your profile: your replays show it."
                        } else {
                            "Saved to your profile. Your role hides it from others for now."
                        },
                        false,
                    );
                }
                (Some(204), _) => {
                    self.reesabers.profile.setup = Some(ProfileSetup::None);
                    self.reesabers_say(
                        "Every list is empty, so your profile's setup is cleared.",
                        false,
                    );
                }
                (Some(401), _) => {
                    self.reesabers.profile.refused = true;
                    self.reesabers_say("Log in on BeatLeader to save your setup.", true);
                }
                (Some(400), _) => {
                    let raw = error_text();
                    let trimmed = raw.strip_prefix('"').unwrap_or(&raw);
                    let trimmed = trimmed.strip_suffix('"').unwrap_or(trimmed).trim();
                    let text = if trimmed.is_empty() {
                        "the server refused the setup"
                    } else {
                        trimmed
                    };
                    let stop = if text.ends_with(['.', '!', '?']) {
                        ""
                    } else {
                        "."
                    };
                    let hint = rs::save_hint(text);
                    let hint = if hint.is_empty() {
                        String::new()
                    } else {
                        format!(" {hint}")
                    };
                    self.reesabers_say(&format!("Not saved: {text}{stop}{hint}"), true);
                }
                (Some(status), _) => {
                    self.reesabers_say(&format!("Saving failed ({status})."), true)
                }
                (None, _) => {
                    let why = reply
                        .result
                        .as_ref()
                        .err()
                        .map(|f| f.message.clone())
                        .unwrap_or_default();
                    self.reesabers_say(&format!("Saving failed: {why}"), true);
                }
            },
            Call::Remove => match status {
                Some(s) if (200..300).contains(&s) => {
                    self.reesabers.profile.setup = Some(ProfileSetup::None);
                    self.reesabers_say("Your profile's setup is removed.", false);
                }
                Some(401) => self.reesabers_say("Log in on BeatLeader first.", true),
                Some(s) => self.reesabers_say(&format!("Removing failed ({s})."), true),
                None => {
                    let why = reply
                        .result
                        .as_ref()
                        .err()
                        .map(|f| f.message.clone())
                        .unwrap_or_default();
                    self.reesabers_say(&format!("Removing failed: {why}"), true);
                }
            },
        }
        self.event("reesabersProfile", json!({"status": status}));
        self.reesabers.serial += 1;
        true
    }
}
