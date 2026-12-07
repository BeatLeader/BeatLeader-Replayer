//! "Add to playlist": the viewer's replay playlists, the replay's note in them, the requests that add and remove it.

use bsr_shell_core::json::{obj_set, Json};
use bsr_shell_core::number::{js_number, js_trim};

use super::edit::{plural, Role};
use super::vote::Vote;
use super::ReplayType;

pub const NOTE_PLACEHOLDER: &str = "Note for this replay, e.g. what to watch for (optional)";
pub const NOTE_MAX_LENGTH: usize = 500;
pub const LOADING: &str = "Loading your playlists...";
pub const LOAD_FAILED: &str = "Couldn't load your playlists.";
pub const EMPTY: &str = "No replay playlists you can edit yet.";
pub const NEW_PLAYLIST: &str = "New replay playlist";
pub const NEW_TITLE: &str = "Favorite replays";
pub const CREATE: &str = "Create";
pub const CLOSE_TITLE: &str = "Close (Esc)";
pub const TITLE_PLACEHOLDER: &str = "Title";

/// A replay as the playlist API names it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReplayRef {
    pub replay_type: ReplayType,
    pub id: f64,
}

impl ReplayRef {
    /// The item to add: `{replayType, id, description}`, the description only when the note has text.
    pub fn item(&self, note: &str) -> Json {
        let mut item = vec![
            (
                "replayType".to_owned(),
                Json::str(self.replay_type.as_str()),
            ),
            ("id".to_owned(), Json::Num(self.id)),
        ];
        let description = js_trim(note);
        if !description.is_empty() {
            obj_set(&mut item, "description", Json::str(description));
        }
        Json::Obj(item)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PickerItem {
    pub id: f64,
    pub replay_type: Option<String>,
    pub replay_id: Option<f64>,
    pub description: String,
}

impl PickerItem {
    pub fn from_json(item: &Json) -> PickerItem {
        PickerItem {
            id: item.get("id").and_then(Json::as_f64).unwrap_or(0.0),
            replay_type: item
                .get("replayType")
                .and_then(Json::as_str)
                .map(str::to_owned),
            replay_id: item.get("replayId").and_then(Json::as_f64),
            description: item
                .get("description")
                .filter(|d| d.truthy())
                .map(Json::to_js_string)
                .unwrap_or_default(),
        }
    }

    fn is(&self, replay: ReplayRef) -> bool {
        self.replay_type.as_deref() == Some(replay.replay_type.as_str())
            && self.replay_id == Some(replay.id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct UserPlaylist {
    pub id: f64,
    pub title: String,
    pub cover: String,
    pub role: Role,
    pub items: Vec<PickerItem>,
}

impl UserPlaylist {
    pub fn from_json(playlist: &Json) -> UserPlaylist {
        let text = |key: &str| {
            playlist
                .get(key)
                .filter(|v| !matches!(v, Json::Null))
                .map(Json::to_js_string)
                .unwrap_or_default()
        };
        UserPlaylist {
            id: playlist.get("id").and_then(Json::as_f64).unwrap_or(0.0),
            title: text("title"),
            cover: playlist_cover(playlist),
            role: Role::from_name(&text("role")),
            items: playlist
                .get("items")
                .and_then(Json::as_array)
                .unwrap_or(&[])
                .iter()
                .map(PickerItem::from_json)
                .collect(),
        }
    }

    pub fn entry(&self, replay: ReplayRef) -> Option<&PickerItem> {
        self.items.iter().find(|item| item.is(replay))
    }

    pub fn entry_index(&self, replay: ReplayRef) -> Option<usize> {
        self.items.iter().position(|item| item.is(replay))
    }

    pub fn entry_mut(&mut self, replay: ReplayRef) -> Option<&mut PickerItem> {
        self.items.iter_mut().find(|item| item.is(replay))
    }

    pub fn details(&self) -> String {
        let shared = if self.role == Role::Editor {
            " · shared with you"
        } else {
            ""
        };
        format!("{}{shared}", plural(self.items.len() as u64, "replay"))
    }

    pub fn path(&self) -> String {
        format!("/v2/playlist/{}", js_number(self.id))
    }
}

pub fn playlist_cover(playlist: &Json) -> String {
    playlist_cover_on(playlist, "https://beatleader.com")
}

/// `website`: [`super::website_url`]'s, whose default icon stands in for a missing cover.
pub fn playlist_cover_on(playlist: &Json, website: &str) -> String {
    playlist
        .get("cover")
        .filter(|cover| cover.truthy())
        .map(Json::to_js_string)
        .unwrap_or_else(|| format!("{website}/assets/defaultplaylisticon.png"))
}

/// A replay playlist the viewer owns or edits, without a running vote.
pub fn is_editable_replay_playlist(playlist: &Json, now_ms: f64) -> bool {
    let replays = playlist.get("type").and_then(Json::as_str) == Some("replays");
    let role = playlist.get("role").and_then(Json::as_str).unwrap_or("");
    let voting = playlist
        .get("vote")
        .filter(|vote| vote.truthy())
        .is_some_and(|vote| Vote::from_json(vote).is_running(now_ms));
    replays && Role::from_name(role).can_edit() && !voting
}

/// /v2/user/playlists: the replay playlists the viewer owns or edits, none with a running vote.
pub fn editable_replay_playlists(list: &Json, now_ms: f64) -> Vec<UserPlaylist> {
    list.as_array()
        .unwrap_or(&[])
        .iter()
        .filter(|playlist| is_editable_replay_playlist(playlist, now_ms))
        .map(UserPlaylist::from_json)
        .collect()
}

pub fn containing_count(playlists: &[UserPlaylist], replay: ReplayRef) -> usize {
    playlists
        .iter()
        .filter(|playlist| playlist.entry(replay).is_some())
        .count()
}

#[derive(Clone, Debug, PartialEq)]
pub struct PickerNote {
    pub value: String,
    pub placeholder: String,
}

/// The note the dialog opens with: the replay's note where its playlists agree.
pub fn picker_note(playlists: &[UserPlaylist], replay: ReplayRef) -> PickerNote {
    let mut notes: Vec<&str> = Vec::new();
    for entry in playlists
        .iter()
        .filter_map(|playlist| playlist.entry(replay))
    {
        if !notes.contains(&entry.description.as_str()) {
            notes.push(&entry.description);
        }
    }
    PickerNote {
        value: if notes.len() == 1 {
            notes[0].to_owned()
        } else {
            String::new()
        },
        placeholder: if notes.len() > 1 {
            format!(
                "Its notes differ between the {} playlists that have it, type one to use everywhere",
                notes.len()
            )
        } else {
            NOTE_PLACEHOLDER.into()
        },
    }
}

pub fn note_hint(containing: usize, saved: bool) -> String {
    if containing == 0 {
        return String::new();
    }
    let place = if containing == 1 {
        "the playlist".to_owned()
    } else {
        format!("the {containing} playlists")
    };
    if saved {
        format!("Saved to {place} that have it.")
    } else {
        format!("Note changes save to {place} that have it, and go with new adds.")
    }
}

pub fn row_title(is_in: bool) -> &'static str {
    if is_in {
        "Remove the replay from this playlist"
    } else {
        "Add the replay to this playlist"
    }
}

/// The playlists whose entry of the replay has another note: (playlist id, entry id).
pub fn note_targets(playlists: &[UserPlaylist], replay: ReplayRef, note: &str) -> Vec<(f64, f64)> {
    let description = js_trim(note);
    playlists
        .iter()
        .filter_map(|playlist| {
            let entry = playlist.entry(replay)?;
            (entry.description != description).then_some((playlist.id, entry.id))
        })
        .collect()
}

pub fn create_body(title: &str, replay: ReplayRef, note: &str) -> Json {
    Json::Obj(vec![
        ("playlistTitle".into(), Json::str(title)),
        ("replays".into(), Json::Arr(vec![replay.item(note)])),
    ])
}
