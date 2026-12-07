use bsr_shell_core::json::Json;

use crate::link::{Link, Source};
use crate::setup::{Group, Setup};
use crate::tables::{list_index, list_of, MAX_GROUPS};

/// Group `index` of list `key` put on the other hand too: None for a list without another hand (or no such group),
/// Err the message when the other hand is full.
pub fn mirror_group(mine: &Setup, key: &str, index: usize) -> Result<Option<Setup>, String> {
    let Some(other) = list_of(key).and_then(|list| {
        list.category()
            .lists
            .iter()
            .copied()
            .find(|other| *other != key)
    }) else {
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
    // A template literal writes a missing name "undefined".
    let text =
        |value: Option<&Json>| value.map_or_else(|| "undefined".to_owned(), Json::to_js_string);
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
        text(record.get("name")),
        text(file.and_then(|file| file.get("name"))),
        names.join(" and ")
    );
    Added {
        setup,
        show_mine: source == Source::None && !linked,
        message,
    }
}
