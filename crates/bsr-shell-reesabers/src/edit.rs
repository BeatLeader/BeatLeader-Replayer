use bsr_shell_core::json::{js_text, Json};

use crate::link::{Link, Source};
use crate::setup::{Group, Setup};
use crate::tables::{list_index, list_of, SetupList, MAX_GROUPS};

/// The list of the other hand (None: the category has one list).
pub fn other_hand(key: &str) -> Option<&'static SetupList> {
    let list = list_of(key)?;
    let other = list.category().lists.iter().find(|other| **other != key)?;
    list_of(other)
}

/// Group `index` of list `key` put on the other hand too: None for a list without another hand (or no such group),
/// Err the message when the other hand is full.
pub fn mirror_group(mine: &Setup, key: &str, index: usize) -> Result<Option<Setup>, String> {
    let Some(other) = other_hand(key).map(|list| list.key) else {
        return Ok(None);
    };
    let (Some(from), Some(to)) = (list_index(key), list_index(other)) else {
        return Ok(None);
    };
    if mine.lists[to].len() >= MAX_GROUPS {
        let name = list_of(other).map_or("", |list| list.name);
        return Err(format!("{name} already has {MAX_GROUPS} groups."));
    }
    let Some(group) = mine.lists[from].get(index) else {
        return Ok(None);
    };
    let mut next = mine.clone();
    next.lists[to].push(group.clone());
    Ok(Some(next))
}

/// The mod's CopyHandOnClick: list `key`'s groups replaced with copies of the other hand's, their settings as they are
/// (a Same hand color then takes this hand's notes color). None without another hand, or when it's empty.
pub fn copy_other_hand(mine: &Setup, key: &str) -> Option<Setup> {
    let to = list_index(key)?;
    let from = list_index(other_hand(key)?.key)?;
    if mine.lists[from].is_empty() {
        return None;
    }
    let mut next = mine.clone();
    next.lists[to] = mine.lists[from].clone();
    Some(next)
}

/// What the copy from the other hand says: its label, its tooltip, and the question when this hand has groups (the
/// mod's ConfirmationDialog).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CopyHand {
    pub label: String,
    pub title: String,
    pub question: Option<String>,
    pub enabled: bool,
}

pub fn copy_hand(mine: &Setup, key: &str) -> Option<CopyHand> {
    let (list, other) = (list_of(key)?, other_hand(key)?);
    let side = if other.hand == 0 { "left" } else { "right" };
    let enabled = !mine.list(other.key).is_empty();
    let title = if enabled {
        format!(
            "Replace the {} groups with copies of the {} ones, settings included.",
            list.name, other.name
        )
    } else {
        format!("{} is empty.", other.name)
    };
    let question = (!mine.list(key).is_empty()).then(|| {
        format!(
            "Replace the {} presets with copies of the {} ones?",
            list.name, other.name
        )
    });
    Some(CopyHand {
        label: format!("Copy from {side}"),
        title,
        question,
        enabled,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Added {
    pub setup: Setup,
    /// Show turns to Mine.
    pub show_mine: bool,
    pub message: String,
}

/// A file of a portal preset (`record`: normalize_record's) added to lists of the viewer's own setup (a full list stays
/// as it is); Show turns to Mine when it is None and no link sets the setup.
pub fn add_file(
    mine: &Setup,
    record: &Json,
    file_id: f64,
    lists: &[&str],
    source: Source,
    link: Option<&Link>,
) -> Added {
    let mut setup = mine.clone();
    let preset_id = record.get("id").cloned().unwrap_or(Json::Null);
    for key in lists {
        let Some(i) = list_index(key) else { continue };
        if setup.lists[i].len() < MAX_GROUPS {
            setup.lists[i].extend(Group::new(&preset_id, &Json::Num(file_id)));
        }
    }
    let linked = matches!(link, Some(Link::Setup { .. } | Link::Source { .. }));
    let file = record
        .get("files")
        .and_then(Json::as_array)
        .unwrap_or(&[])
        .iter()
        .find(|file| file.get("id") == Some(&Json::Num(file_id)));
    let names: Vec<&str> = lists
        .iter()
        .filter_map(|key| list_of(key))
        .map(|list| list.name)
        .collect();
    let message = format!(
        "{} ({}) added to {}.",
        js_text(record.get("name")),
        js_text(file.and_then(|file| file.get("name"))),
        names.join(" and ")
    );
    Added {
        setup,
        show_mine: source == Source::None && !linked,
        message,
    }
}
