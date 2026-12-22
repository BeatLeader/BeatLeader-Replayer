//! The ReeSabers sub-tabs' asks.

use bsr_shell_core::json::Json;
use bsr_shell_core::query::Params;
use bsr_shell_reesabers::{self as rs, Link, PlayerSetup, Setup, Source};
use serde_json::json;

use super::view::ReeAction;
use crate::app::extras::PAGE_URL;
use crate::app::setting_keys as keys;
use crate::app::App;

impl App {
    pub(super) fn reesabers_save_mine(&mut self, setup: &Setup) {
        self.set(keys::REESABERS_SETUP, setup.to_json());
        self.reesabers_forget_local(setup);
    }

    /// Why the profile save and the link wait: the setup's local presets by name.
    pub(super) fn reesabers_local_notice(&self) -> Option<String> {
        let names = rs::local_names(&self.reesabers_mine(), &self.reesabers.records);
        rs::local_notice(&names)
    }

    fn reesabers_show_mine(&mut self) {
        self.set(keys::REESABERS_SOURCE, Json::str(Source::Mine.as_str()));
    }

    pub(super) fn reesabers_say(&mut self, text: &str, error: bool) {
        self.reesabers.message = Some((text.to_owned(), error));
        self.reesabers.serial += 1;
    }

    pub(in crate::app) fn reesabers_action(&mut self, action: ReeAction) {
        let picks = matches!(
            action,
            ReeAction::KeepLink
                | ReeAction::CopyPlayer
                | ReeAction::Add { .. }
                | ReeAction::LoadLocalUrl(_)
                | ReeAction::LoadProfile
        );
        if let Some(refusal) = self.reesabers_pick_refusal().filter(|_| picks) {
            return if matches!(action, ReeAction::LoadLocalUrl(_)) {
                self.reesabers_local_say(refusal.to_owned(), true)
            } else {
                self.reesabers_say(refusal, true)
            };
        }
        if matches!(action, ReeAction::CopyLink | ReeAction::SaveProfile) {
            if let Some(notice) = self.reesabers_local_notice() {
                return self.reesabers_say(&notice, true);
            }
        }
        match action {
            ReeAction::Source(source) => {
                self.set(keys::REESABERS_SOURCE, Json::str(source.as_str()))
            }
            ReeAction::KeepLink => {
                if let Some(Link::Setup { setup, .. }) = self.reesabers.link.clone() {
                    self.reesabers_keep(&setup);
                }
            }
            ReeAction::CopyPlayer => {
                if let Some(PlayerSetup::Setup(setup)) =
                    self.reesabers.player.as_ref().map(|p| p.setup.clone())
                {
                    self.reesabers_keep(&setup);
                }
            }
            ReeAction::Mine(setup) => self.reesabers_save_mine(&setup),
            ReeAction::Add {
                record,
                cover,
                file_id,
                lists,
            } => self.reesabers_add(&record, cover, file_id, &lists),
            ReeAction::Browse(scope, browse) => {
                self.reesabers.browsers[scope.index()].browse = browse;
                self.reesabers_search(scope);
            }
            ReeAction::CopyLink => self.reesabers_copy_link(),
            ReeAction::SaveProfile => self.reesabers_profile_save(),
            ReeAction::LoadLocalUrl(text) => self.reesabers_local_url(&text),
            ReeAction::LoadProfile => self.reesabers_profile_load(),
            ReeAction::RemoveProfile => self.reesabers_profile_remove(),
        }
    }

    pub(super) fn reesabers_keep(&mut self, setup: &Setup) {
        self.reesabers_save_mine(setup);
        self.reesabers_show_mine();
        self.reesabers_say(rs::KEPT, false);
    }

    /// A portal file into the viewer's own lists; Show turns to Mine when nothing else is shown.
    fn reesabers_add(
        &mut self,
        record: &Json,
        cover: Option<String>,
        file_id: f64,
        lists: &[&'static str],
    ) {
        self.reesabers_remember(record, cover);
        if record.get("id").is_none() {
            return;
        }
        let source = rs::source_of(
            self.reesabers.link.as_ref(),
            self.settings.get(keys::REESABERS_SOURCE),
        );
        let added = rs::add_file(
            &self.reesabers_mine(),
            record,
            file_id,
            lists,
            source,
            self.reesabers.link.as_ref(),
        );
        self.reesabers_save_mine(&added.setup);
        if added.show_mine {
            self.reesabers_show_mine();
        }
        self.reesabers_say(&added.message, false);
    }

    fn reesabers_copy_link(&mut self) {
        let mine = self.reesabers_mine();
        let base = self
            .copy_url(false, false)
            .unwrap_or_else(|| PAGE_URL.to_owned());
        let (head, query) = base.split_once('?').unwrap_or((base.as_str(), ""));
        let mut params = Params::parse(query);
        params.delete("reesaber");
        params.set("reesetup", &rs::encode_setup(&mine));
        let url = format!("{head}?{}", params.to_query());
        crate::platform::set_clipboard_text(&url);
        self.event("copied", json!({"url": url, "reesabers": true}));
        self.reesabers_say(rs::LINK_COPIED, false);
    }
}
