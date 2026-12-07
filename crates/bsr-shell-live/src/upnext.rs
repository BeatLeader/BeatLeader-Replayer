//! The announced next map (PROTOCOL 1.7): fetched ahead, and its card in the menu and over a switch that loads.

use bsr_shell_core::json::{js_text, Json};

use crate::channel::{countdown_text, up_next_key, up_next_matches};
use crate::js::{present, truthy, utf16_slice};

const HASH_LENGTH: usize = 40;

/// The announced map fetched ahead.
#[derive(Clone, Debug, PartialEq)]
pub struct Prefetch {
    pub key: String,
    /// The hash's first 40 characters, lowercased.
    pub hash: String,
    pub mode: String,
    pub difficulty: Option<String>,
}

impl Prefetch {
    pub fn of(announcement: &Json, key: String) -> Prefetch {
        Prefetch {
            key,
            hash: utf16_slice(&js_text(announcement.get("hash")), HASH_LENGTH).to_lowercase(),
            mode: present(Some(announcement), "mode")
                .map_or_else(|| "Standard".into(), Json::to_js_string),
            difficulty: present(Some(announcement), "difficulty").map(Json::to_js_string),
        }
    }

    /// The announcement it was made for, as `up_next_matches` reads one.
    pub fn announcement(&self) -> Json {
        Json::Obj(vec![
            ("hash".into(), Json::str(&self.hash)),
            ("mode".into(), Json::str(&self.mode)),
            (
                "difficulty".into(),
                self.difficulty.as_deref().map_or(Json::Null, Json::str),
            ),
        ])
    }

    /// The recording `summary` plays its map.
    pub fn matches(&self, summary: Option<&Json>) -> bool {
        up_next_matches(Some(&self.announcement()), summary)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum UpNextChange {
    /// Another map announced: the prefetch made before (if any) goes, this one is made.
    Prefetch(Prefetch),
    /// Cleared by the streamer (or skipped): the prefetch goes.
    Drop,
    /// The prefetch stays: the same map, or cleared as its recording starts (it is that load's).
    Keep,
}

/// An `upNext` event or the state's (`announcement` None: cleared); `prefetch`: the one made; `recording`: the
/// channel's.
pub fn up_next_change(
    announcement: Option<&Json>,
    prefetch: Option<&Prefetch>,
    recording: Option<&Json>,
) -> UpNextChange {
    let announcement = announcement.filter(|announcement| announcement.truthy());
    if let Some(key) = up_next_key(announcement) {
        if prefetch.is_none_or(|prefetch| prefetch.key != key) {
            return UpNextChange::Prefetch(Prefetch::of(announcement.unwrap(), key));
        }
        return UpNextChange::Keep;
    }
    let (None, Some(prefetch)) = (announcement, prefetch) else {
        return UpNextChange::Keep;
    };
    let recording = recording
        .filter(|recording| recording.truthy())
        .filter(|recording| !truthy(recording.get("finished")));
    if recording.is_some() && prefetch.matches(recording) {
        UpNextChange::Keep
    } else {
        UpNextChange::Drop
    }
}

/// When the card shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardMoment {
    /// The menu between maps, a map ended.
    Menu,
    /// A switch that has to load.
    Loading,
    /// The next map started (its recording is in, the menu still plays).
    Starting,
}

impl CardMoment {
    pub fn of(name: &str) -> Option<CardMoment> {
        match name {
            "menu" => Some(CardMoment::Menu),
            "loading" => Some(CardMoment::Loading),
            "starting" => Some(CardMoment::Starting),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            CardMoment::Menu => "menu",
            CardMoment::Loading => "loading",
            CardMoment::Starting => "starting",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct UpNextCard {
    /// "Up next" or "Starting".
    pub label: &'static str,
    /// The countdown to its start.
    pub when: Option<String>,
    pub title: String,
    pub chips: Vec<String>,
    pub by: String,
    /// "Requested by name" and the avatar.
    pub requested_by: Option<(String, String)>,
    pub cover: String,
    /// The card's identity: it is drawn again when this changes.
    pub key: String,
}

/// The card: the announcement (`value`), or while a switch loads or starts the one the server cleared as its map
/// started (`last_value`); `now`: server ms.
pub fn up_next_card(
    value: Option<&Json>,
    last_value: Option<&Json>,
    moment: Option<CardMoment>,
    now: f64,
) -> Option<UpNextCard> {
    let moment = moment?;
    let value = value.filter(|value| value.truthy());
    let starting = matches!(moment, CardMoment::Loading | CardMoment::Starting);
    let announcement =
        value.or_else(|| last_value.filter(|last_value| starting && last_value.truthy()))?;
    let starts_at = announcement.get("startsAt").and_then(Json::as_f64);
    let when = countdown_text(starts_at, now);
    let label = if starting { "Starting" } else { "Up next" };
    let text = |key: &str| present(Some(announcement), key).map(Json::to_js_string);
    let mut chips = Vec::new();
    if let Some(difficulty) = present(Some(announcement), "difficulty") {
        chips.push(match difficulty.as_str() {
            Some("ExpertPlus") => "Expert+".into(),
            _ => difficulty.to_js_string(),
        });
    }
    if let Some(mode) =
        present(Some(announcement), "mode").filter(|mode| mode.as_str() != Some("Standard"))
    {
        chips.push(mode.to_js_string());
    }
    let by: Vec<String> = ["songAuthor", "mapper"]
        .iter()
        .filter_map(|key| text(key))
        .collect();
    let cover = text("coverUrl")
        .or_else(|| {
            let song = present(present(Some(announcement), "map"), "song");
            present(song, "coverImage").map(Json::to_js_string)
        })
        .unwrap_or_default();
    let key = format!(
        "{}|{}|{when}|{}",
        up_next_key(Some(announcement)).unwrap_or_else(|| "null".into()),
        js_text(announcement.get("setAt")),
        moment.as_str()
    );
    Some(UpNextCard {
        label,
        when: (value.is_some() && !when.is_empty() && !starting).then_some(when),
        title: text("songName").unwrap_or_else(|| match text("key") {
            Some(key) => format!("BeatSaver {key}"),
            None => "A map".into(),
        }),
        chips,
        by: by.join(" · "),
        requested_by: present(Some(announcement), "requestedBy").map(|requester| {
            (
                format!("Requested by {}", js_text(requester.get("name"))),
                present(Some(requester), "avatar").map_or_else(String::new, Json::to_js_string),
            )
        }),
        cover,
        key,
    })
}
