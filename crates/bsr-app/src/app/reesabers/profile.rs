//! The viewer's setup in their BeatLeader profile: GET / PUT / DELETE /user/reesabers.

use bsr_shell_reesabers::{self as rs, ProfileBody, ProfileChange, ProfileLoad, RemoveAnswer};
use serde_json::json;

use crate::account::{Body, HttpRequest, Method};
use crate::app::App;
use crate::net::Reply;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum ProfileUser {
    /// Logged in, BeatLeader has not said who yet.
    #[default]
    Checking,
    LoggedOut,
    LoggedIn {
        supporter: bool,
        name: String,
        role: String,
    },
}

impl ProfileUser {
    pub fn pick_refusal(&self) -> Option<&'static str> {
        match self {
            ProfileUser::Checking => Some(rs::PICK_CHECKING),
            ProfileUser::LoggedOut => Some(rs::PICK_LOG_IN),
            ProfileUser::LoggedIn { supporter, .. } => (!supporter).then_some(rs::PICK_SUPPORTERS),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfileView {
    pub user: ProfileUser,
    /// None while it loads.
    pub setup: Option<ProfileLoad>,
}

enum Call {
    Load,
    Save,
    Remove,
}

#[derive(Default)]
pub(super) struct Profile {
    setup: Option<ProfileLoad>,
    /// BeatLeader answered 401: logged out for this section.
    refused: bool,
    calls: Vec<(u64, Call)>,
}

/// The answer's text: its body, or the failure's (an API call's error answer).
fn reply_text(reply: &Reply) -> String {
    let bytes = match &reply.result {
        Ok(bytes) => bytes,
        Err(failure) => &failure.body,
    };
    String::from_utf8_lossy(bytes).into_owned()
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

    fn reesabers_profile_user(&self) -> ProfileUser {
        match self.account_player() {
            _ if self.reesabers.profile.refused => ProfileUser::LoggedOut,
            Some(player) => ProfileUser::LoggedIn {
                supporter: bsr_shell_play::settings_apply::has_profile_role(&player.role),
                name: player.name.clone(),
                role: player.role.clone(),
            },
            None if self.account_known() => ProfileUser::LoggedOut,
            None => ProfileUser::Checking,
        }
    }

    pub(super) fn reesabers_profile_view(&self) -> ProfileView {
        ProfileView {
            user: self.reesabers_profile_user(),
            setup: self.reesabers.profile.setup.clone(),
        }
    }

    pub(super) fn reesabers_pick_refusal(&self) -> Option<&'static str> {
        self.reesabers_profile_user().pick_refusal()
    }

    pub(super) fn reesabers_profile_save(&mut self) {
        let mine = self.reesabers_mine().to_json().stringify();
        self.reesabers_say(rs::SAVING, false);
        self.reesabers_profile_call(Method::Put, Some(Body::json(mine)), Call::Save);
    }

    pub(super) fn reesabers_profile_load(&mut self) {
        if let Some(ProfileLoad::Setup(body)) = self.reesabers.profile.setup.clone() {
            self.reesabers_keep(&body.setup);
        }
    }

    pub(super) fn reesabers_profile_remove(&mut self) {
        self.reesabers_profile_call(Method::Delete, None, Call::Remove);
    }

    /// The answer's presets remembered.
    fn reesabers_profile_presets(&mut self, body: &ProfileBody) {
        for preset in &body.presets {
            self.reesabers_remember(preset, None);
        }
    }

    pub(in crate::app) fn reesabers_profile_reply(&mut self, reply: &Reply) -> bool {
        let calls = &mut self.reesabers.profile.calls;
        let Some(k) = calls.iter().position(|(r, _)| *r == reply.id) else {
            return false;
        };
        let (_, call) = calls.remove(k);
        let status = reply.status;
        let why = reply
            .result
            .as_ref()
            .err()
            .map(|f| f.message.clone())
            .unwrap_or_default();
        let text = if status.is_some() {
            reply_text(reply)
        } else {
            why
        };
        match call {
            Call::Load => {
                let load = rs::load_answer(status, &text);
                match &load {
                    ProfileLoad::Setup(body) => self.reesabers_profile_presets(body),
                    ProfileLoad::LoggedOut => self.reesabers.profile.refused = true,
                    ProfileLoad::Empty | ProfileLoad::Unread => {}
                }
                if load != ProfileLoad::LoggedOut {
                    self.reesabers.profile.setup = Some(load);
                }
            }
            Call::Save => {
                let (answer, body) = rs::save_answer(status, &text);
                let said = rs::save_reply(answer);
                match said.change {
                    ProfileChange::Saved => {
                        if let Some(body) = body {
                            self.reesabers_profile_presets(&body);
                            self.reesabers_save_mine(&body.setup);
                            self.reesabers.profile.setup = Some(ProfileLoad::Setup(Box::new(body)));
                        }
                    }
                    ProfileChange::Cleared => {
                        self.reesabers.profile.setup = Some(ProfileLoad::Empty)
                    }
                    ProfileChange::LoggedOut => self.reesabers.profile.refused = true,
                    ProfileChange::Unchanged => {}
                }
                self.reesabers_say(&said.text, said.error);
            }
            Call::Remove => {
                let said = rs::remove_reply(match status {
                    Some(status) => RemoveAnswer::Status(status),
                    None => RemoveAnswer::Failed(&text),
                });
                if said.change == ProfileChange::Cleared {
                    self.reesabers.profile.setup = Some(ProfileLoad::Empty);
                }
                self.reesabers_say(&said.text, said.error);
            }
        }
        self.event("reesabersProfile", json!({"status": status}));
        self.reesabers.serial += 1;
        true
    }
}
