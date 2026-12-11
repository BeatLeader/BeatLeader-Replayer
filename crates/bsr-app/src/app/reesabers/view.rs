//! What the Sabers and Notes tabs' ReeSabers sub-tabs show and ask.

use std::sync::Arc;

use bsr_shell_core::json::Json;
use bsr_shell_reesabers::{self as rs, BrowseQuery, Link, Origin, Setup, ShowControl, Source};

use super::{Effective, Scope};
use crate::app::App;

/// What the ReeSabers sub-tabs ask of the app.
#[derive(Clone, Debug)]
pub enum ReeAction {
    Source(Source),
    /// The link's setup kept as the viewer's own.
    KeepLink,
    /// The replay player's setup copied to the viewer's own.
    CopyPlayer,
    /// The viewer's own setup as the editor changed it.
    Mine(Setup),
    /// A portal file added to lists: its card's record, the card's cover.
    Add {
        record: Json,
        cover: Option<String>,
        file_id: f64,
        lists: Vec<&'static str>,
    },
    Browse(Scope, BrowseQuery),
    CopyLink,
    /// A local preset from the URL typed.
    LoadLocalUrl(String),
    SaveProfile,
    LoadProfile,
    RemoveProfile,
}

/// A preset file as the UI lists it.
#[derive(Clone, Debug)]
pub struct FileView {
    pub id: f64,
    pub name: String,
    pub root_type: Option<u32>,
}

type Cover = Option<(String, Option<Arc<Vec<u8>>>)>;

#[derive(Clone, Debug)]
pub struct RecordView {
    pub id: f64,
    pub name: String,
    pub author: String,
    pub files: Vec<FileView>,
    /// The cover's URL and bytes once in.
    pub cover: Cover,
    /// A local preset's origin ("on this device", "from example.com") and whether it's a URL's.
    pub local: Option<(String, bool)>,
}

#[derive(Clone, Debug)]
pub struct CardView {
    pub id: f64,
    pub name: String,
    pub owner: String,
    pub parts: u32,
    pub cover: Cover,
    /// The card's record (normalize_record); None when its id isn't one.
    pub record: Option<Json>,
    pub files: Vec<FileView>,
}

#[derive(Clone, Debug)]
pub struct ReeView {
    /// The module is bundled.
    pub available: bool,
    pub error: String,
    pub show: ShowControl,
    /// A link sets it (its text); Keep is offered for a link's setup.
    pub link: Option<(String, bool)>,
    pub player_line: String,
    pub player_copy: bool,
    /// "Your setup shows when ..." and whether Show mine is offered.
    pub mine_note: Option<(String, bool)>,
    pub mine: Setup,
    pub records: Vec<RecordView>,
    pub missing: Vec<f64>,
    pub scopes: [ScopeView; 2],
    pub message: Option<(String, bool)>,
    pub profile: super::ProfileView,
    /// Why the profile save and the link wait.
    pub local_notice: Option<String>,
    /// What the last local load said, whether one is on its way, how many were added this run.
    pub local_message: Option<(String, bool)>,
    pub local_loading: bool,
    pub local_added: u64,
}

impl ReeView {
    pub fn record(&self, id: f64) -> Option<&RecordView> {
        self.records.iter().find(|r| r.id == id)
    }

    pub fn scope(&self, scope: Scope) -> &ScopeView {
        &self.scopes[scope.index()]
    }
}

/// A tab's part: its status, its presets browser.
#[derive(Clone, Debug)]
pub struct ScopeView {
    pub status: String,
    pub note: String,
    /// A link or the player's drawn setup opens the tab's ReeSabers (until the viewer picks a sub-tab).
    pub auto_open: bool,
    pub browse: BrowseQuery,
    pub cards: Option<Vec<CardView>>,
    pub total: u32,
    pub browse_error: String,
    pub browse_loading: bool,
}

pub(super) fn files_of(record: &Json) -> Vec<FileView> {
    record
        .get("files")
        .and_then(Json::as_array)
        .unwrap_or(&[])
        .iter()
        .map(|f| FileView {
            id: f.get("id").and_then(Json::as_f64).unwrap_or(0.0),
            name: f.get("name").map(Json::to_js_string).unwrap_or_default(),
            root_type: f.get("rootType").and_then(Json::as_f64).map(|r| r as u32),
        })
        .collect()
}

pub(super) fn text_of(v: Option<&Json>) -> String {
    v.filter(|v| !matches!(v, Json::Null))
        .map(Json::to_js_string)
        .unwrap_or_default()
}

impl App {
    fn reesabers_image(&self, url: &str) -> Option<Arc<Vec<u8>>> {
        self.reesabers
            .images
            .iter()
            .find(|(x, _)| x == url)
            .and_then(|(_, b)| b.clone())
    }

    fn reesabers_record_view(&self, id: f64, record: &Json) -> RecordView {
        let cover = self
            .reesabers
            .covers
            .iter()
            .find(|(k, _)| *k == id)
            .map(|(_, url)| (url.clone(), self.reesabers_image(url)));
        RecordView {
            id,
            name: text_of(record.get("name")),
            author: text_of(record.get("author")),
            files: files_of(record),
            cover,
            local: rs::local_origin(record).map(|origin| {
                let link = record
                    .get("files")
                    .and_then(Json::as_array)
                    .and_then(|files| files.first())
                    .is_some_and(|file| file.get("link").is_some());
                (origin, link)
            }),
        }
    }

    fn reesabers_auto_open(&self, scope: Scope, effective: &Effective) -> bool {
        let drawn: Vec<&str> = match (effective, &self.reesabers.drawn) {
            (Effective::Setup(_, Origin::Player), Some(outcome)) => outcome
                .slots
                .iter()
                .filter(|s| s.drawn)
                .map(|s| s.list)
                .collect(),
            _ => Vec::new(),
        };
        scope.auto_open(self.reesabers.link.as_ref(), &drawn)
    }

    /// The Sabers tab's ReeSabers section (made again only when something changed).
    pub(in crate::app) fn reesabers_view(&mut self) -> Option<Arc<ReeView>> {
        if let Some((serial, view)) = &self.reesabers.view {
            if *serial == self.reesabers.serial {
                return Some(view.clone());
            }
        }
        let available = self.reesabers.module.is_some();
        let (source, effective) = self.reesabers_effective();
        let mine = self.reesabers_mine();
        let profile = self.reesabers_profile_view();
        let uploads = self.custom_uploads();
        let scopes = Scope::ALL.map(|scope| {
            let b = &self.reesabers.browsers[scope.index()];
            let cards = b.cards.as_ref().map(|cards| {
                cards
                    .iter()
                    .map(|c| CardView {
                        cover: c
                            .cover
                            .as_ref()
                            .map(|(url, _)| (url.clone(), self.reesabers_image(url))),
                        ..c.clone()
                    })
                    .collect()
            });
            let r = &self.reesabers;
            let situation = rs::Situation {
                shown: effective.shown(),
                link: r.link.as_ref(),
                uploads: &uploads,
                drawn: r.drawn.as_ref().map(|outcome| outcome.slots.as_slice()),
                failure: &r.failure,
                apply_error: &r.apply_error,
            };
            ScopeView {
                status: scope.status(&situation),
                note: scope.not_drawn_note(&effective.shown()),
                auto_open: self.reesabers_auto_open(scope, &effective),
                browse: b.browse.clone(),
                cards,
                total: b.total,
                browse_error: b.error.clone(),
                browse_loading: b.request.is_some(),
            }
        });
        let r = &self.reesabers;
        let error = rs::errors_line(r.link_error.unwrap_or(""), &r.apply_error, &r.failure);
        let player = r.player.as_ref().map(|p| (p.name.as_str(), &p.setup));
        let game_view = self.applier.game_view;
        let show = rs::show_control(source, game_view, player);
        let player_line = rs::player_line(player, game_view, &r.records);
        let mine_note = rs::mine_note(&effective.shown(), &mine, r.link.as_ref())
            .map(|note| (note.text, note.show_mine));
        let local_notice = self.reesabers_local_notice();
        let r = &self.reesabers;
        let records = r
            .records
            .iter()
            .map(|(id, record)| self.reesabers_record_view(*id, record))
            .collect();
        let view = Arc::new(ReeView {
            available,
            error,
            show,
            link: r
                .link
                .as_ref()
                .map(|l| (l.text().to_owned(), matches!(l, Link::Setup { .. }))),
            player_line: player_line.text,
            player_copy: player_line.copy,
            mine_note,
            mine,
            records,
            missing: r.missing.iter().map(|(k, _)| *k).collect(),
            scopes,
            message: r.message.clone(),
            profile,
            local_notice,
            local_message: r.local_message.clone(),
            local_loading: r.local_load.is_some(),
            local_added: r.local_added,
        });
        self.reesabers.view = Some((self.reesabers.serial, view.clone()));
        Some(view)
    }
}
