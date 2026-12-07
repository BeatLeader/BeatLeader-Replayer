//! What the Sabers and Notes tabs' ReeSabers sub-tabs say: what draws and from where, the replay player's setup, when
//! the viewer's own shows.

use bsr_shell_core::json::Json;
use bsr_shell_core::number::js_number;

use crate::equip::SlotInfo;
use crate::link::{Link, Source};
use crate::scope::Scope;
use crate::setup::Setup;
use crate::shown::{Origin, PlayerSetup, Shown};
use crate::tables::CATEGORIES;

/// A value as a template literal writes it ("undefined" when missing).
fn template(value: Option<&Json>) -> String {
    value.map_or_else(|| "undefined".to_owned(), Json::to_js_string)
}

/// Values as Array.prototype.join writes them (a missing or null one empty), each once (a Set's).
fn join_once(values: impl Iterator<Item = Option<Json>>, separator: &str) -> String {
    let mut seen: Vec<Option<Json>> = Vec::new();
    for value in values {
        if !seen.contains(&value) {
            seen.push(value);
        }
    }
    seen.iter()
        .map(|value| match value {
            None | Some(Json::Null) => String::new(),
            Some(value) => value.to_js_string(),
        })
        .collect::<Vec<_>>()
        .join(separator)
}

/// "X by A (file) on both sabers", or each hand's stack ("X + Y on the left saber, the base game saber on the right").
pub fn hands_text(slots: &[SlotInfo]) -> String {
    let hand = |list: &str| {
        let stack: Vec<String> = slots
            .iter()
            .filter(|slot| slot.list == list && slot.drawn)
            .map(|slot| {
                let author = slot
                    .author
                    .as_ref()
                    .filter(|author| author.truthy())
                    .map(|author| format!(" by {}", author.to_js_string()))
                    .unwrap_or_default();
                let preset = template(slot.preset.as_ref());
                let file = template(slot.file.as_ref());
                format!("{preset}{author} ({file})")
            })
            .collect();
        if stack.is_empty() {
            "the base game saber".to_owned()
        } else {
            stack.join(" + ")
        }
    };
    let (left, right) = (hand("leftSabers"), hand("rightSabers"));
    if left == right {
        format!("{left} on both sabers")
    } else {
        format!("{left} on the left saber, {right} on the right")
    }
}

/// What the module draws: the sabers ([`hands_text`]) when a saber slot draws, then the notes, bombs, platform and
/// headset ("ReeNote on the notes, Christmas_Tree on the platform"); empty when nothing.
pub fn drawn_text(slots: &[SlotInfo]) -> String {
    let drawn: Vec<&SlotInfo> = slots.iter().filter(|slot| slot.drawn).collect();
    let names = |list: &str| {
        let presets = drawn.iter().filter(|slot| slot.list == list);
        join_once(presets.map(|slot| slot.preset.clone()), " + ")
    };
    let mut parts = Vec::new();
    if drawn
        .iter()
        .any(|slot| slot.list == "leftSabers" || slot.list == "rightSabers")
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
        let names = names(list);
        if !names.is_empty() {
            parts.push(format!("{names} on {place}"));
        }
    }
    parts.join(", ")
}

/// Each shown category's presets by name ("Sabers: X, Y; Notes: Z"), "empty" for none. `records`: the presets'
/// records by id (normalize_record's); a preset without one is "#<id>".
pub fn summary(setup: &Setup, records: &[(f64, Json)]) -> String {
    let name = |id: f64| match records.iter().find(|(known, _)| *known == id) {
        Some((_, record)) => record.get("name").cloned(),
        None => Some(Json::Str(format!("#{}", js_number(id)))),
    };
    let parts: Vec<String> = CATEGORIES
        .iter()
        .filter(|category| category.shown)
        .filter_map(|category| {
            let groups = category.lists.iter().flat_map(|key| setup.list(key));
            let ids: Vec<f64> = groups.map(|group| group.preset_id).collect();
            (!ids.is_empty()).then(|| {
                let names = join_once(ids.into_iter().map(name), ", ");
                format!("{}: {names}", category.name)
            })
        })
        .collect();
    if parts.is_empty() {
        "empty".to_owned()
    } else {
        parts.join("; ")
    }
}

/// What a scope's status line is made of.
#[derive(Clone, Copy, Debug)]
pub struct Situation<'a> {
    pub shown: Shown<'a>,
    pub link: Option<&'a Link>,
    /// The categories uploaded custom models draw instead.
    pub uploads: &'a [&'a str],
    /// The module's slots (none: nothing applied).
    pub drawn: Option<&'a [SlotInfo]>,
    /// Why the module stopped.
    pub failure: &'a str,
    pub apply_error: &'a str,
}

impl Scope {
    /// What draws and from where.
    pub fn status(self, now: &Situation) -> String {
        let slots: Vec<SlotInfo> = now
            .drawn
            .unwrap_or(&[])
            .iter()
            .filter(|slot| self.has_list(slot.list))
            .cloned()
            .collect();
        let drawn = drawn_text(&slots);
        let from = match now.shown {
            Shown::Setup(_, Origin::Player) => "the player's setup",
            Shown::Setup(_, Origin::Link) => "the link",
            _ => "your setup",
        };
        let (one, many) = (self.one(), self.many());
        let uploaded: Vec<String> = self
            .categories()
            .filter(|category| now.uploads.contains(&category.id))
            .map(|category| category.name.to_lowercase())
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
        if let Some(Link::Pending { text, .. }) = now.link {
            return format!("Loading {text}...");
        }
        let setup = match now.shown {
            Shown::Wait => return "Looking for the player's setup...".to_owned(),
            _ if !now.failure.is_empty() => {
                return format!("ReeSabers stopped with an error: the base game {many} show. A change to the setup starts it again.");
            }
            _ if !drawn.is_empty() => return format!("Drawing {drawn}, from {from}."),
            Shown::Nothing => return format!("The base game {many} show."),
            Shown::Setup(setup, _) => setup,
        };
        if !self.lists().any(|key| !setup.list(key).is_empty()) {
            format!("No {one} preset in {from}: the base game {many} show.")
        } else if now.apply_error.is_empty() {
            format!("Loading the {many}...")
        } else {
            format!("The base game {many} show.")
        }
    }

    /// The scope's categories the shown setup has groups in but nothing draws, with their notes.
    pub fn not_drawn_note(self, shown: &Shown) -> String {
        let Shown::Setup(setup, _) = shown else {
            return String::new();
        };
        let missing: Vec<_> = self
            .categories()
            .filter(|category| {
                !category.drawn && category.lists.iter().any(|key| !setup.list(key).is_empty())
            })
            .collect();
        if missing.is_empty() {
            return String::new();
        }
        let names: Vec<String> = missing
            .iter()
            .map(|category| category.name.to_lowercase())
            .collect();
        let notes: Vec<&str> = missing
            .iter()
            .map(|category| category.note.unwrap_or(""))
            .collect();
        format!("Not drawn: {}. {}", names.join(", "), notes.join(" "))
    }
}

/// The link's, the module's and the apply's errors in one line.
pub fn errors_line(link_error: &str, apply_error: &str, failure: &str) -> String {
    [link_error, apply_error, failure]
        .into_iter()
        .filter(|error| !error.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The replay player's line, and whether its setup can be copied to the viewer's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerLine {
    pub text: String,
    pub copy: bool,
}

/// `player`: the replay player's name and setup (none: no BeatLeader replay); `records` as [`summary`]'s.
pub fn player_line(
    player: Option<(&str, &PlayerSetup)>,
    game_view: bool,
    source: Source,
    link: Option<&Link>,
    records: &[(f64, Json)],
) -> PlayerLine {
    let line = |text: String, copy: bool| PlayerLine { text, copy };
    let Some((name, setup)) = player else {
        let text = if game_view {
            ""
        } else {
            "Player's setups show on BeatLeader replays of supporters who saved one."
        };
        return line(text.to_owned(), false);
    };
    match setup {
        PlayerSetup::Loading => line(format!("Looking for {name}'s setup..."), false),
        PlayerSetup::Missing => {
            let linked = matches!(link, Some(Link::Setup { .. } | Link::Pending { .. }));
            let end = if source == Source::Player && !linked {
                ": yours shows instead, if you have one."
            } else {
                "."
            };
            line(format!("{name} has no saved setup{end}"), false)
        }
        PlayerSetup::Setup(setup) => {
            let groups = setup.shown_group_count();
            let s = if groups == 1 { "" } else { "s" };
            let summary = summary(setup, records);
            line(
                format!("{name}'s setup: {groups} group{s} ({summary})."),
                true,
            )
        }
    }
}

/// When the viewer's own setup shows while another one does, and whether Show mine is offered (no link sets it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MineNote {
    pub text: String,
    pub show_mine: bool,
}

pub fn mine_note(shown: &Shown, mine: &Setup, link: Option<&Link>) -> Option<MineNote> {
    let Shown::Setup(_, origin) = shown else {
        return None;
    };
    if *origin == Origin::Mine || mine.is_empty() {
        return None;
    }
    let when = if *origin == Origin::Link {
        "the page's link sets none"
    } else {
        "Show is Mine, or the player has none"
    };
    Some(MineNote {
        text: format!("Your setup shows when {when}."),
        show_mine: link.is_none(),
    })
}
