//! The Sabers tab's asks.

use bsr_shell_core::json::Json;
use bsr_shell_core::query::Params;
use bsr_shell_reesabers::{self as rs, Link, PlayerSetup, Setup, Source};
use serde_json::json;

use super::view::{files_of, text_of, ReeAction};
use crate::app::extras::PAGE_URL;
use crate::app::setting_keys as keys;
use crate::app::App;

const KEPT: &str = "Kept as your setup.";

impl App {
    fn reesabers_save_mine(&mut self, setup: &Setup) {
        self.set(keys::REESABERS_SETUP, setup.to_json());
    }

    fn reesabers_show_mine(&mut self) {
        self.set(keys::REESABERS_SOURCE, Json::str(Source::Mine.as_str()));
    }

    fn reesabers_say(&mut self, text: &str, error: bool) {
        self.reesabers.message = Some((text.to_owned(), error));
        self.reesabers.serial += 1;
    }

    pub(in crate::app) fn reesabers_action(&mut self, action: ReeAction) {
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
            ReeAction::Browse(browse) => {
                self.reesabers.browse = browse;
                self.reesabers_search();
            }
            ReeAction::CopyLink => self.reesabers_copy_link(),
            ReeAction::SaveOnWeb => {
                let url = format!(
                    "{PAGE_URL}?reesetup={}",
                    rs::encode_setup(&self.reesabers_mine())
                );
                crate::platform::open_url(&url);
                self.event("reesabersSaveOnWeb", json!({"url": url}));
                self.reesabers_say("The page opened with your setup: there, Keep it as mine, then Save to my profile.", false);
            }
        }
    }

    fn reesabers_keep(&mut self, setup: &Setup) {
        self.reesabers_save_mine(setup);
        self.reesabers_show_mine();
        self.reesabers_say(KEPT, false);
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
        let (Some(preset_id), name) = (record.get("id").cloned(), text_of(record.get("name")))
        else {
            return;
        };
        let mut mine = self.reesabers_mine();
        for key in lists {
            if let (Some(i), Some(group)) = (
                rs::list_index(key),
                rs::Group::new(&preset_id, &Json::Num(file_id)),
            ) {
                if mine.lists[i].len() < rs::MAX_GROUPS {
                    mine.lists[i].push(group);
                }
            }
        }
        self.reesabers_save_mine(&mine);
        let source = rs::source_of(
            self.reesabers.link.as_ref(),
            self.settings.get(keys::REESABERS_SOURCE),
        );
        if source == Source::None
            && !matches!(
                self.reesabers.link,
                Some(Link::Setup { .. } | Link::Source { .. })
            )
        {
            self.reesabers_show_mine();
        }
        let file = files_of(record)
            .into_iter()
            .find(|f| f.id == file_id)
            .map(|f| f.name)
            .unwrap_or_default();
        let names: Vec<&str> = lists
            .iter()
            .filter_map(|k| rs::list_of(k))
            .map(|l| l.name)
            .collect();
        self.reesabers_say(
            &format!("{name} ({file}) added to {}.", names.join(" and ")),
            false,
        );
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
        self.reesabers_say(
            "Link copied: it shows your setup to anyone opening it.",
            false,
        );
    }
}
