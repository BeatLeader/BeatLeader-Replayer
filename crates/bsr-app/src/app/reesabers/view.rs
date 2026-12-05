//! What the Sabers and Notes tabs' ReeSabers sub-tabs show and ask.

use std::sync::Arc;

use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_number;
use bsr_shell_reesabers::{self as rs, Link, Origin, PlayerSetup, Setup, Source};

use super::{Effective, PlayerState, Scope};
use crate::app::App;

pub const PAGE_SIZE: u32 = 24;

/// The portal browser's sort.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PresetSort {
    #[default]
    New,
    Trending,
    Updated,
    Top,
    Downloads,
    Comments,
    Name,
}

impl PresetSort {
    pub const ALL: [PresetSort; 7] = [
        PresetSort::New,
        PresetSort::Trending,
        PresetSort::Updated,
        PresetSort::Top,
        PresetSort::Downloads,
        PresetSort::Comments,
        PresetSort::Name,
    ];

    /// The portal's `sort` parameter.
    pub fn id(self) -> &'static str {
        match self {
            PresetSort::New => "new",
            PresetSort::Trending => "trending",
            PresetSort::Updated => "updated",
            PresetSort::Top => "top",
            PresetSort::Downloads => "downloads",
            PresetSort::Comments => "comments",
            PresetSort::Name => "name",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            PresetSort::New => "Newest",
            PresetSort::Trending => "Trending",
            PresetSort::Updated => "Updated",
            PresetSort::Top => "Top rated",
            PresetSort::Downloads => "Downloads",
            PresetSort::Comments => "Comments",
            PresetSort::Name => "Name",
        }
    }
}

/// The portal browser's query.
#[derive(Clone, Debug, PartialEq)]
pub struct Browse {
    pub search: String,
    pub sort: PresetSort,
    pub desc: bool,
    pub parts: u32,
    pub tags: u32,
    pub page: u32,
}

impl Default for Browse {
    fn default() -> Browse {
        Browse {
            search: String::new(),
            sort: PresetSort::New,
            desc: true,
            parts: 0,
            tags: 0,
            page: 1,
        }
    }
}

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
    Browse(Scope, Browse),
    CopyLink,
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
    pub source: Source,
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
    pub browse: Browse,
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

/// "X by A (file) on both sabers", or each hand's stack.
fn hands_text(slots: &[rs::SlotInfo]) -> String {
    let hand = |list: &str| {
        let parts: Vec<String> = slots
            .iter()
            .filter(|s| s.list == list && s.drawn)
            .map(|s| {
                let author = text_of(s.author.as_ref());
                format!(
                    "{}{} ({})",
                    text_of(s.preset.as_ref()),
                    if author.is_empty() {
                        String::new()
                    } else {
                        format!(" by {author}")
                    },
                    text_of(s.file.as_ref())
                )
            })
            .collect();
        if parts.is_empty() {
            "the base game saber".to_owned()
        } else {
            parts.join(" + ")
        }
    };
    let (left, right) = (hand("leftSabers"), hand("rightSabers"));
    if left == right {
        format!("{left} on both sabers")
    } else {
        format!("{left} on the left saber, {right} on the right")
    }
}

/// What the module draws: the sabers (hands_text) when a saber slot draws, then the notes, bombs, platform and headset
/// ("ReeNote on the notes, Christmas_Tree on the platform"); empty when nothing.
fn drawn_text(slots: &[rs::SlotInfo]) -> String {
    let drawn: Vec<&rs::SlotInfo> = slots.iter().filter(|s| s.drawn).collect();
    let names = |list: &str| {
        let mut names: Vec<String> = Vec::new();
        for n in drawn
            .iter()
            .filter(|s| s.list == list)
            .map(|s| text_of(s.preset.as_ref()))
        {
            if !names.contains(&n) {
                names.push(n);
            }
        }
        names.join(" + ")
    };
    let mut parts = Vec::new();
    if drawn
        .iter()
        .any(|s| s.list == "leftSabers" || s.list == "rightSabers")
    {
        parts.push(hands_text(slots));
    }
    let (left, right) = (names("leftNotes"), names("rightNotes"));
    if !left.is_empty() && left == right {
        parts.push(format!("{left} on the notes"));
    } else {
        if !left.is_empty() {
            parts.push(format!("{left} on the left notes"));
        }
        if !right.is_empty() {
            parts.push(format!("{right} on the right notes"));
        }
    }
    for (list, place) in [
        ("bombs", "the bombs"),
        ("platform", "the platform"),
        ("headset", "the headset"),
    ] {
        let n = names(list);
        if !n.is_empty() {
            parts.push(format!("{n} on {place}"));
        }
    }
    parts.join(", ")
}

/// The tab's categories' notes for what the setup has but nothing draws.
fn not_drawn_note(scope: Scope, effective: &Effective) -> String {
    let Effective::Setup(s, _) = effective else {
        return String::new();
    };
    let missing: Vec<&rs::Category> = scope
        .categories()
        .filter(|c| !c.drawn && c.lists.iter().any(|k| !s.list(k).is_empty()))
        .collect();
    if missing.is_empty() {
        return String::new();
    }
    let names: Vec<String> = missing.iter().map(|c| c.name.to_lowercase()).collect();
    let notes: Vec<&str> = missing.iter().filter_map(|c| c.note).collect();
    format!("Not drawn: {}. {}", names.join(", "), notes.join(" "))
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
        }
    }

    fn reesabers_status(&self, scope: Scope, effective: &Effective, uploads: &[&str]) -> String {
        let r = &self.reesabers;
        let slots: Vec<rs::SlotInfo> = r
            .drawn
            .iter()
            .flat_map(|o| &o.slots)
            .filter(|s| scope.has_list(s.list))
            .cloned()
            .collect();
        let drawn = drawn_text(&slots);
        let from = match effective {
            Effective::Setup(_, Origin::Player) => "the player's setup",
            Effective::Setup(_, Origin::Link) => "the link",
            _ => "your setup",
        };
        let many = scope.many();
        let uploaded: Vec<String> = scope
            .categories()
            .filter(|c| uploads.contains(&c.id))
            .map(|c| c.name.to_lowercase())
            .collect();
        if !uploaded.is_empty() {
            let drawing = if drawn.is_empty() {
                String::new()
            } else {
                format!(" Drawing {drawn}, from {from}.")
            };
            return format!(
                "Uploaded {} are enabled in Custom model.{drawing}",
                uploaded.join(" and ")
            );
        }
        match (&r.link, effective) {
            (Some(Link::Pending { text, .. }), _) => format!("Loading {text}..."),
            (_, Effective::Wait) => "Looking for the player's setup...".to_owned(),
            _ if !r.failure.is_empty() => format!("ReeSabers stopped with an error: the base game {many} show. A change to the setup starts it again."),
            _ if !drawn.is_empty() => format!("Drawing {drawn}, from {from}."),
            (_, Effective::Nothing) => format!("The base game {many} show."),
            (_, Effective::Setup(s, _)) if !scope.lists().any(|k| !s.list(k).is_empty()) => format!("No {} preset in {from}: the base game {many} show.", scope.one()),
            _ if r.apply_error.is_empty() => format!("Loading the {many}..."),
            _ => format!("The base game {many} show."),
        }
    }

    /// A link (its source, or its setup with lists in the tab; with none in any, the first tab's) or the player's setup
    /// drawing in the tab.
    fn reesabers_auto_open(&self, scope: Scope, effective: &Effective) -> bool {
        let linked = match &self.reesabers.link {
            Some(Link::Source { .. }) => true,
            Some(Link::Setup { setup, .. }) => {
                let named = |s: Scope| s.lists().any(|k| !setup.list(k).is_empty());
                if Scope::ALL.into_iter().any(named) {
                    named(scope)
                } else {
                    scope == Scope::ALL[0]
                }
            }
            _ => false,
        };
        let drawn = matches!(effective, Effective::Setup(_, Origin::Player))
            && self
                .reesabers
                .drawn
                .as_ref()
                .is_some_and(|o| o.slots.iter().any(|s| s.drawn && scope.has_list(s.list)));
        linked || drawn
    }

    /// The setup's presets by category, by name.
    fn reesabers_summary(&self, setup: &Setup) -> String {
        let name_of = |id: f64| {
            self.reesabers
                .records
                .iter()
                .find(|(k, _)| *k == id)
                .map(|(_, record)| text_of(record.get("name")))
                .unwrap_or_else(|| format!("#{}", js_number(id)))
        };
        let parts: Vec<String> = rs::CATEGORIES
            .iter()
            .filter(|c| c.shown)
            .filter_map(|c| {
                let mut names: Vec<String> = Vec::new();
                for k in c.lists {
                    for g in setup.list(k) {
                        let n = name_of(g.preset_id);
                        if !names.contains(&n) {
                            names.push(n);
                        }
                    }
                }
                (!names.is_empty()).then(|| format!("{}: {}", c.name, names.join(", ")))
            })
            .collect();
        if parts.is_empty() {
            "empty".to_owned()
        } else {
            parts.join("; ")
        }
    }

    /// The player's line, and whether Copy is offered.
    fn reesabers_player_line(&self, source: Source) -> (String, bool) {
        let linked = matches!(
            self.reesabers.link,
            Some(Link::Setup { .. } | Link::Pending { .. })
        );
        let Some(PlayerState { name, setup, .. }) = &self.reesabers.player else {
            return (
                if self.applier.game_view {
                    String::new()
                } else {
                    "Player's setups show on BeatLeader replays of supporters who saved one."
                        .to_owned()
                },
                false,
            );
        };
        match setup {
            PlayerSetup::Loading => (format!("Looking for {name}'s setup..."), false),
            PlayerSetup::Missing => (
                format!(
                    "{name} has no saved setup{}",
                    if source == Source::Player && !linked {
                        ": yours shows instead, if you have one."
                    } else {
                        "."
                    }
                ),
                false,
            ),
            PlayerSetup::Setup(s) => {
                let n = s.shown_group_count();
                (
                    format!(
                        "{name}'s setup: {n} group{} ({}).",
                        if n == 1 { "" } else { "s" },
                        self.reesabers_summary(s)
                    ),
                    true,
                )
            }
        }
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
            ScopeView {
                status: self.reesabers_status(scope, &effective, &uploads),
                note: not_drawn_note(scope, &effective),
                auto_open: self.reesabers_auto_open(scope, &effective),
                browse: b.browse.clone(),
                cards,
                total: b.total,
                browse_error: b.error.clone(),
                browse_loading: b.request.is_some(),
            }
        });
        let r = &self.reesabers;
        let error = [
            r.link_error.unwrap_or(""),
            r.apply_error.as_str(),
            r.failure.as_str(),
        ]
        .iter()
        .filter(|s| !s.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(" ");
        let (player_line, player_copy) = self.reesabers_player_line(source);
        let mine_note = match &effective {
            Effective::Setup(_, origin) if *origin != Origin::Mine && !mine.is_empty() => Some((
                format!(
                    "Your setup shows when {}.",
                    if *origin == Origin::Link {
                        "the link sets none"
                    } else {
                        "Show is Mine, or the player has none"
                    }
                ),
                r.link.is_none(),
            )),
            _ => None,
        };
        let records = r
            .records
            .iter()
            .map(|(id, record)| self.reesabers_record_view(*id, record))
            .collect();
        let view = Arc::new(ReeView {
            available,
            error,
            source,
            link: r
                .link
                .as_ref()
                .map(|l| (l.text().to_owned(), matches!(l, Link::Setup { .. }))),
            player_line,
            player_copy,
            mine_note,
            mine,
            records,
            missing: r.missing.iter().map(|(k, _)| *k).collect(),
            scopes,
            message: r.message.clone(),
            profile,
        });
        self.reesabers.view = Some((self.reesabers.serial, view.clone()));
        Some(view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(
        list: &'static str,
        preset: &str,
        author: Option<&str>,
        file: &str,
        drawn: bool,
    ) -> rs::SlotInfo {
        rs::SlotInfo {
            list,
            index: 0,
            preset_id: 1.0,
            file_id: 2.0,
            file: Some(Json::str(file)),
            preset: Some(Json::str(preset)),
            author: author.map(Json::str),
            drawn,
        }
    }

    #[test]
    fn words_the_hands() {
        let both = [
            slot("leftSabers", "X", Some("A"), "x.reesaber", true),
            slot("rightSabers", "X", Some("A"), "x.reesaber", true),
        ];
        assert_eq!(hands_text(&both), "X by A (x.reesaber) on both sabers");
        let stack = [
            slot("leftSabers", "X", None, "x", true),
            slot("leftSabers", "Y", None, "y", true),
            slot("rightSabers", "Z", None, "z", false),
            slot("leftNotes", "N", None, "n", true),
        ];
        assert_eq!(
            hands_text(&stack),
            "X (x) + Y (y) on the left saber, the base game saber on the right"
        );
        assert_eq!(drawn_text(&stack), "X (x) + Y (y) on the left saber, the base game saber on the right, N on the left notes");
        let things = [
            slot("leftNotes", "N", None, "n", true),
            slot("rightNotes", "N", None, "n", true),
            slot("platform", "T", None, "t", true),
            slot("platform", "T", None, "t2", true),
            slot("headset", "H", None, "h", true),
            slot("leftMenu", "M", None, "m", false),
        ];
        assert_eq!(
            drawn_text(&things),
            "N on the notes, T on the platform, H on the headset"
        );
        assert_eq!(drawn_text(&things[5..]), "");
    }

    #[test]
    fn sorts_by_portal_id() {
        assert_eq!(Browse::default().sort.id(), "new");
        assert_eq!(PresetSort::Top.label(), "Top rated");
    }
}
