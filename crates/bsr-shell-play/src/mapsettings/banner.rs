//! The settings panel's map settings banner and the marks of the rows a request holds: a setting's label and value as
//! the panel shows them (shared/settings-panel.json's rows: a switch's on / off, a select's option text, the volume
//! levels in percent).

use bsr_shell_core::json::{self, Json};
use bsr_shell_core::number::{js_parse_float, js_trim};
use bsr_shell_core::volume::{clamp01, volume_label};

use super::comparable_text;

/// The volume levels' rows (the bar's popover and the Audio tab): their labels.
pub const VOLUME_LABELS: [(&str, &str); 3] = [
    ("volume", "Master"),
    ("musicMix", "Music"),
    ("hitSoundMix", "Hit sounds"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowKind {
    Switch,
    Range,
    Select,
    Color,
    Highlight,
}

const KINDS: [(&str, RowKind); 5] = [
    ("switch", RowKind::Switch),
    ("range", RowKind::Range),
    ("select", RowKind::Select),
    ("color", RowKind::Color),
    ("highlight", RowKind::Highlight),
];

#[derive(Clone, Debug)]
struct Row {
    key: String,
    kind: RowKind,
    label: String,
    /// (value, text)
    options: Vec<(String, String)>,
}

/// The settings panel's rows by setting key: the first row of each key, groups' rows included.
#[derive(Clone, Debug, Default)]
pub struct SettingRows(Vec<Row>);

impl SettingRows {
    /// shared/settings-panel.json.
    pub fn parse(panel: &str) -> SettingRows {
        let panel = json::parse(panel).unwrap_or(Json::Null);
        let mut rows = SettingRows::default();
        for tab in panel
            .get("tabs")
            .and_then(Json::as_array)
            .unwrap_or_default()
        {
            rows.walk(tab.get("items"));
        }
        rows
    }

    fn walk(&mut self, items: Option<&Json>) {
        for item in items.and_then(Json::as_array).unwrap_or_default() {
            if item.get("group").is_some() {
                self.walk(item.get("items"));
            }
            for (name, kind) in KINDS {
                let Some(key) = item.get(name).and_then(Json::as_str) else {
                    continue;
                };
                let Some(label) = item.get("label") else {
                    continue;
                };
                if self.row(key).is_some() {
                    continue;
                }
                let options = item
                    .get("options")
                    .and_then(Json::as_array)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|option| {
                        let option = option.as_array()?;
                        Some((
                            option.first()?.to_js_string(),
                            option
                                .get(1)
                                .map_or_else(|| "undefined".into(), Json::to_js_string),
                        ))
                    })
                    .collect();
                self.0.push(Row {
                    key: key.to_owned(),
                    kind,
                    label: label.to_js_string(),
                    options,
                });
            }
        }
    }

    fn row(&self, key: &str) -> Option<&Row> {
        self.0.iter().find(|r| r.key == key)
    }

    /// The row's label (a volume level's, else the panel's), else the key.
    pub fn label(&self, key: &str) -> String {
        VOLUME_LABELS
            .iter()
            .find(|v| v.0 == key)
            .map(|v| v.1.to_owned())
            .or_else(|| self.row(key).map(|r| r.label.clone()))
            .unwrap_or_else(|| key.to_owned())
    }

    /// A value as the row shows it (None: undefined); `option_text(key, value, text)`: an option's text as the page
    /// changed it (the Environment row's "map").
    pub fn text(
        &self,
        key: &str,
        value: Option<&Json>,
        option_text: &dyn Fn(&str, &str, &str) -> String,
    ) -> String {
        let string = value.map_or_else(|| "undefined".into(), Json::to_js_string);
        if VOLUME_LABELS.iter().any(|v| v.0 == key) {
            return volume_label(clamp01(js_parse_float(&string)));
        }
        match self.row(key) {
            Some(row) if row.kind == RowKind::Switch => (if value.is_some_and(Json::truthy) {
                "on"
            } else {
                "off"
            })
            .to_owned(),
            Some(row) if row.kind == RowKind::Select => row
                .options
                .iter()
                .find(|o| o.0 == string)
                .map_or(string.clone(), |o| {
                    js_trim(&option_text(key, &o.0, &o.1)).to_owned()
                }),
            _ => string,
        }
    }
}

/// A map's settings request as the settings hold it.
#[derive(Clone, Copy, Debug)]
pub struct MapLayer<'a> {
    pub values: &'a [(String, Json)],
    /// key -> where the request set it ("Player options")
    pub sources: &'a [(String, Json)],
    pub applied: bool,
}

impl MapLayer<'_> {
    fn source(&self, key: &str) -> String {
        json::obj_get(self.sources, key).map_or_else(|| "undefined".into(), Json::to_js_string)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Plain,
    /// As the user's.
    Same,
    /// Not applied.
    Skipped,
}

impl LineKind {
    pub fn name(self) -> &'static str {
        match self {
            LineKind::Plain => "",
            LineKind::Same => "same",
            LineKind::Skipped => "skipped",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct BannerLine {
    pub label: String,
    pub value: String,
    pub title: String,
    pub kind: LineKind,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Banner {
    pub shown: bool,
    pub applied: bool,
    /// Revert / Apply: a request is there.
    pub toggle_shown: bool,
    pub title: String,
    pub detail: String,
    pub lines: Vec<BannerLine>,
}

/// What the banner says.
pub struct BannerFacts<'a> {
    pub map: Option<MapLayer<'a>>,
    /// The user's own value of a setting.
    pub user: &'a dyn Fn(&str) -> Option<Json>,
    /// The request's fields that do not apply: (label, value, reason).
    pub skipped: &'a [(String, String, String)],
    /// The Vivify content's marks.
    pub vivify_marks: usize,
    /// The game's view: requests start not applied.
    pub game_view: bool,
}

/// The banner: Revert / Apply and the details' lines; `option_text` as [`SettingRows::text`]'s.
pub fn banner(
    rows: &SettingRows,
    facts: &BannerFacts,
    option_text: &dyn Fn(&str, &str, &str) -> String,
) -> Banner {
    let map = facts.map;
    let shown = map.is_some() || facts.vivify_marks > 0;
    if !shown {
        return Banner::default();
    }
    let applied = map.is_some_and(|m| m.applied);
    let shown_value = |key: &str, value: Option<&Json>| rows.text(key, value, option_text);
    let same = |key: &str, value: &Json| {
        comparable_text(Some(value)) == comparable_text((facts.user)(key).as_ref())
    };
    let keys: Vec<&(String, Json)> = map.map_or_else(Vec::new, |m| m.values.iter().collect());
    let differ = keys.iter().filter(|(k, v)| !same(k, v)).count();
    let title = match map {
        Some(_) if applied => "Map settings override applied",
        Some(_) => "Map settings override available",
        None => "Settings set by this Vivify map",
    };
    let mut parts = Vec::new();
    if map.is_some() {
        let count = keys.len();
        parts.push(format!(
            "This map sets {count} setting{}{}",
            if count > 1 { "s" } else { "" },
            if differ > 0 {
                format!(
                    " ({differ} differ{} from yours).",
                    if differ > 1 { "" } else { "s" }
                )
            } else {
                ", all as yours.".into()
            }
        ));
    }
    if map.is_some() && !applied && facts.game_view {
        parts.push("Not applied in the game's view.".into());
    }
    if facts.vivify_marks > 0 {
        parts.push("Some settings do not apply to the Vivify content: marked “Vivify”.".into());
    }
    let mut lines: Vec<BannerLine> = keys
        .iter()
        .map(|(k, v)| {
            let mine = (facts.user)(k);
            let as_yours = same(k, v);
            let yours = shown_value(k, mine.as_ref());
            BannerLine {
                label: rows.label(k),
                value: if as_yours {
                    yours
                } else {
                    format!("{yours} → {}", shown_value(k, Some(v)))
                },
                title: map.map_or_else(String::new, |m| m.source(k)),
                kind: if as_yours {
                    LineKind::Same
                } else {
                    LineKind::Plain
                },
            }
        })
        .collect();
    for (label, value, reason) in facts.skipped {
        lines.push(BannerLine {
            label: label.clone(),
            value: if value.is_empty() {
                "not applied".into()
            } else {
                format!("{value}, not applied")
            },
            title: format!("Not applied: {reason}"),
            kind: LineKind::Skipped,
        });
    }
    Banner {
        shown,
        applied,
        toggle_shown: map.is_some(),
        title: title.into(),
        detail: parts.join(" "),
        lines,
    }
}

/// The mark of a row an applied request holds: its title (`yours`: the user's value as the row shows it).
pub fn map_mark_title(map: &MapLayer, key: &str, yours: &str) -> String {
    format!(
        "Set by this map's settings request ({}). Yours: {yours}; back with Revert above, or with Map settings overrides: Ignore (Player tab).",
        map.source(key)
    )
}
