use std::sync::OnceLock;

use super::Tab;
use crate::ui::icons::Icon;

mod colour_cells;
#[cfg(test)]
mod tests;

pub(in crate::ui) use colour_cells::{profile_cells, scheme_cells, ColourCell};

const INDEX_HTML: &str = include_str!("../../../../../../web/index.html");

const NATIVE_LATER: [(&str, &str); 4] = [
    (
        "firefoxCanvas",
        "the page's Firefox canvas choice (not native)",
    ),
    (
        "barCenterTime",
        "the bar's time in its centre (the page's ui.js placeTime)",
    ),
    (
        "randomScoreSource",
        "the random replay's friends / own sources (the login)",
    ),
    (
        "showHeartrate",
        "replay custom data: HeartBeatQuest heart rate",
    ),
];

#[derive(Clone, Debug)]
pub(in crate::ui) enum Control {
    Check(&'static str),
    Range {
        key: &'static str,
        min: f64,
        max: f64,
        step: f64,
    },
    Select {
        key: &'static str,
        options: Vec<(&'static str, &'static str)>,
    },
    Color(&'static str),
    JumpDistance,
    HighlightPaint {
        key: &'static str,
        options: Vec<(&'static str, &'static str)>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::ui) enum When {
    Switch(&'static str, bool),
    Value {
        key: &'static str,
        values: &'static [&'static str],
        among: bool,
    },
}

impl When {
    pub(in crate::ui) fn shows(
        &self,
        truthy: &dyn Fn(&str) -> bool,
        is: &dyn Fn(&str, &str) -> bool,
    ) -> bool {
        match *self {
            When::Switch(key, on) => truthy(key) == on,
            When::Value { key, values, among } => values.iter().any(|v| is(key, v)) == among,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::ui) enum Only {
    Preview,
    Zen,
    Replay,
}

impl Only {
    fn of_class(class: &str) -> Option<Only> {
        let has = |c: &str| class.split(' ').any(|x| x == c);
        if has("mapViewZenOnly") {
            Some(Only::Zen)
        } else if has("mapViewPreviewOnly") {
            Some(Only::Preview)
        } else if has("mapViewReplayOnly") {
            Some(Only::Replay)
        } else {
            None
        }
    }

    pub(in crate::ui) fn shows(&self, preview: bool, zen_notes: bool) -> bool {
        match self {
            Only::Preview => preview,
            Only::Zen => preview && zen_notes,
            Only::Replay => !preview,
        }
    }
}

/// The trail types whose "Trail length" is trailLength (the game trail's is gameTrailLength).
const TRAIL_STYLES: [&str; 3] = ["dim", "timeDependence", "slim"];

fn when_of_class(class: &str) -> Option<When> {
    let has = |c: &str| class.split(' ').any(|x| x == c);
    if has("uprightOn") {
        Some(When::Switch("forceForwardLookDirection", true))
    } else if has("uprightOff") {
        Some(When::Switch("forceForwardLookDirection", false))
    } else if has("trailGame") {
        Some(When::Value {
            key: "trailType",
            values: &["bright"],
            among: true,
        })
    } else if has("trailStyled") {
        Some(When::Value {
            key: "trailType",
            values: &TRAIL_STYLES,
            among: true,
        })
    } else if has("trailAny") {
        Some(When::Value {
            key: "trailType",
            values: &["none"],
            among: false,
        })
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::ui) enum Special {
    MapViewNotes,
    MapViewFolder,
    CameraModes,
    AudioVolume,
    AudioCustomSound,
    EnvironmentParts,
    ColorsScheme,
    ColorsProfile,
    ColorsReset,
}

impl Special {
    pub(in crate::ui) fn keys(self) -> &'static [&'static str] {
        match self {
            Special::AudioVolume => &[
                "volumeMixed",
                "volume",
                "musicMix",
                "hitSoundMix",
                "soundDelay",
            ],
            _ => &[],
        }
    }
}

#[derive(Clone, Debug)]
pub(in crate::ui) enum Item {
    Header(&'static str),
    Row {
        label: &'static str,
        tip: &'static str,
        jump: Option<&'static str>,
        when: Option<When>,
        only: Option<Only>,
        controls: Vec<Control>,
    },
    Special(Special),
    /// `<p class="hint">` without an id (those with one are filled by the page's scripts).
    Hint {
        segs: Vec<HintSeg>,
        mod_tab: Option<Tab>,
        only: Option<Only>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(in crate::ui) struct HintSeg {
    pub(in crate::ui) text: &'static str,
    pub(in crate::ui) bold: bool,
    pub(in crate::ui) goto: Option<Tab>,
}

fn hint_segs(inner: &'static str) -> Vec<HintSeg> {
    let mut out = Vec::new();
    let (mut i, mut bold, mut goto) = (0, false, None);
    while i < inner.len() {
        if inner[i..].starts_with('<') {
            let end = inner[i..].find('>').map_or(inner.len(), |e| i + e + 1);
            let tag = &inner[i..end];
            // `</button` before `</b`, which it starts with.
            if tag.starts_with("<b>") || tag.starts_with("<b ") {
                bold = true;
            } else if tag.starts_with("</button") {
                goto = None;
            } else if tag.starts_with("</b") {
                bold = false;
            } else if tag.starts_with("<button") {
                goto = attr(tag, "data-goto").and_then(|id| id.parse().ok());
            }
            i = end;
        } else {
            let end = inner[i..].find('<').map_or(inner.len(), |e| i + e);
            let text = leak_unescape(&inner[i..end]);
            if !text.is_empty() {
                out.push(HintSeg { text, bold, goto });
            }
            i = end;
        }
    }
    out
}

#[derive(Clone, Debug)]
pub(in crate::ui) struct Pane {
    pub(in crate::ui) tab: Tab,
    pub(in crate::ui) label: &'static str,
    pub(in crate::ui) icon: Option<Icon>,
    pub(in crate::ui) items: Vec<Item>,
}

fn attr(tag: &'static str, name: &str) -> Option<&'static str> {
    let pat = format!(" {name}=\"");
    let at = tag.find(&pat)? + pat.len();
    let end = tag[at..].find('"')? + at;
    Some(&tag[at..end])
}

fn text_after(s: &'static str, from: usize, open: &str) -> Option<&'static str> {
    let at = s[from..].find(open)? + from + open.len();
    let end = s[at..].find('<')? + at;
    Some(s[at..end].trim())
}

fn leak_unescape(s: &'static str) -> &'static str {
    if !s.contains('&') {
        return s;
    }
    let t = s
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ");
    Box::leak(t.into_boxed_str())
}

pub(in crate::ui) fn panes(is_setting: &dyn Fn(&str) -> bool) -> &'static [Pane] {
    static PANES: OnceLock<Vec<Pane>> = OnceLock::new();
    PANES.get_or_init(|| parse(INDEX_HTML, is_setting))
}

fn tab_icon(tag: &'static str) -> Option<Icon> {
    let name = tag.find("fa-").map_or("", |i| {
        let s = &tag[i + 3..];
        &s[..s.find(['"', ' ']).unwrap_or(s.len())]
    });
    name.parse().ok()
}

fn parse(html: &'static str, is_setting: &dyn Fn(&str) -> bool) -> Vec<Pane> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(p) = html[at..].find("<button class=\"settings-tab-button") {
        let start = at + p;
        let end = html[start..]
            .find("</button>")
            .map_or(html.len(), |e| start + e);
        let tag = &html[start..end];
        let label = text_after(html, start, "<span>").unwrap_or("");
        if let Some(tab) = attr(tag, "data-tab").and_then(|id| id.parse().ok()) {
            out.push(Pane {
                tab,
                label: leak_unescape(label),
                icon: tab_icon(tag),
                items: Vec::new(),
            });
        }
        at = end;
    }
    for pane in out.iter_mut() {
        let Some((body_start, body_end)) = pane_body(html, pane.tab.id()) else {
            continue;
        };
        pane.items = if matches!(pane.tab, Tab::Colors | Tab::Environment) {
            compose(
                pane.tab,
                parse_pane(html, body_start, body_end, is_setting, true),
            )
        } else {
            parse_pane(html, body_start, body_end, is_setting, false)
        };
    }
    out
}

fn pane_body(html: &'static str, id: &str) -> Option<(usize, usize)> {
    let marker = "<section class=\"settings-tab-pane tab-pane";
    let mut from = 0;
    while let Some(p) = html[from..].find(marker) {
        let s = from + p;
        let tag_end = html[s..].find('>').map_or(html.len(), |e| s + e);
        if attr(&html[s..tag_end], "data-tab") == Some(id) {
            let body_start = tag_end + 1;
            return Some((
                body_start,
                html[body_start..]
                    .find("</section>")
                    .map_or(html.len(), |e| body_start + e),
            ));
        }
        from = tag_end;
    }
    None
}

pub(in crate::ui) fn hand_built(tab: Tab) -> &'static [Item] {
    static MAP_VIEW: OnceLock<Vec<Item>> = OnceLock::new();
    static CAMERA: OnceLock<Vec<Item>> = OnceLock::new();
    static AUDIO: OnceLock<Vec<Item>> = OnceLock::new();
    let cell = match tab {
        Tab::MapView => &MAP_VIEW,
        Tab::Camera => &CAMERA,
        Tab::Audio => &AUDIO,
        _ => return &[],
    };
    cell.get_or_init(|| {
        let defaults = bsr_shell_core::settings::panel_defaults(true);
        let is_setting = |k: &str| defaults.iter().any(|(d, _)| d == k);
        let Some((s, e)) = pane_body(INDEX_HTML, tab.id()) else {
            return Vec::new();
        };
        compose(tab, parse_pane(INDEX_HTML, s, e, &is_setting, true))
    })
}

fn is_scheme_colour_row(controls: &[Control]) -> bool {
    matches!(controls, [Control::Color(k)] if scheme_cells().iter().any(|c| c.key == *k))
}

fn has_select(controls: &[Control], select: &str) -> bool {
    controls
        .iter()
        .any(|c| matches!(c, Control::Select { key, .. } if *key == select))
}

fn compose(tab: Tab, items: Vec<Item>) -> Vec<Item> {
    const YOUR_MAPS: &str = "Your maps";
    let mut out = Vec::new();
    let mut section: &'static str = "";
    for it in items {
        match &it {
            Item::Header(t) => {
                let t: &'static str = t;
                if tab == Tab::MapView && section == YOUR_MAPS {
                    out.push(Item::Special(Special::MapViewFolder));
                }
                section = t;
                out.push(it);
                match (tab, t) {
                    (Tab::MapView, "Notes") => out.push(Item::Special(Special::MapViewNotes)),
                    (Tab::Camera, "Camera") => out.push(Item::Special(Special::CameraModes)),
                    (Tab::Audio, "Volume") => out.push(Item::Special(Special::AudioVolume)),
                    (Tab::Environment, "Parts") => {
                        out.push(Item::Special(Special::EnvironmentParts))
                    }
                    _ => {}
                }
            }
            Item::Row { controls, .. } if tab == Tab::Colors && is_scheme_colour_row(controls) => {
                if !out
                    .iter()
                    .any(|i| matches!(i, Item::Special(Special::ColorsScheme)))
                {
                    out.push(Item::Special(Special::ColorsScheme));
                }
            }
            Item::Hint { .. } if tab == Tab::Colors && section == "Player's colors" => {
                out.push(it);
                out.push(Item::Special(Special::ColorsProfile));
            }
            Item::Row { controls, .. }
                if tab == Tab::Audio && has_select(controls, "hitSoundChoice") =>
            {
                out.push(it);
                out.push(Item::Special(Special::AudioCustomSound));
            }
            _ => out.push(it),
        }
    }
    if tab == Tab::MapView && section == YOUR_MAPS {
        out.push(Item::Special(Special::MapViewFolder));
    }
    if tab == Tab::Colors {
        out.push(Item::Special(Special::ColorsReset));
    }
    out
}

fn parse_pane(
    html: &'static str,
    start: usize,
    end: usize,
    is_setting: &dyn Fn(&str) -> bool,
    keep_all: bool,
) -> Vec<Item> {
    let mut items = Vec::new();
    let mut i = start;
    // label, tooltip, jump type, condition, controls
    type Reading = Option<(
        &'static str,
        &'static str,
        Option<&'static str>,
        Option<When>,
        Vec<Control>,
    )>;
    let mut row: Reading = None;
    let mut row_only: Option<Only> = None;
    let flush = |row: &mut Reading, items: &mut Vec<Item>, only: Option<Only>| {
        if let Some((label, tip, jump, mut when, mut controls)) = row.take() {
            if let [Control::Select { key, options }, Control::Color(c)] = controls.as_slice() {
                if key.starts_with("hl") && *c == format!("{key}Color") {
                    controls = vec![Control::HighlightPaint {
                        key,
                        options: options.clone(),
                    }];
                }
            }
            // The time dependence trail's colours only with that trail type (by the inputs' ids: their rows have no class).
            if when.is_none()
                && controls
                    .iter()
                    .any(|c| matches!(c, Control::Color("goodTdColor" | "badTdColor")))
            {
                when = Some(When::Value {
                    key: "trailType",
                    values: &["timeDependence"],
                    among: true,
                });
            }
            if !controls.is_empty() {
                items.push(Item::Row {
                    label,
                    tip,
                    jump,
                    when,
                    only,
                    controls,
                });
            }
        }
    };
    while i < end {
        let Some(p) = html[i..end].find('<') else {
            break;
        };
        let s = i + p;
        let tag_end = html[s..end].find('>').map_or(end, |e| s + e + 1);
        let tag = &html[s..tag_end];
        if tag.starts_with("<p")
            && attr(tag, "class").is_some_and(|c| c.split(' ').any(|c| c == "hint"))
            && attr(tag, "id").is_none()
        {
            flush(&mut row, &mut items, row_only);
            let close = html[tag_end..end].find("</p>").map_or(end, |e| tag_end + e);
            let segs = hint_segs(&html[tag_end..close]);
            if !segs.is_empty() {
                items.push(Item::Hint {
                    segs,
                    mod_tab: attr(tag, "data-mod").and_then(|id| id.parse().ok()),
                    only: Only::of_class(attr(tag, "class").unwrap_or("")),
                });
            }
            i = close;
            continue;
        } else if tag.starts_with("<h3") {
            flush(&mut row, &mut items, row_only);
            if let Some(t) = text_after(html, s, ">") {
                items.push(Item::Header(leak_unescape(t)));
            }
        } else if tag.starts_with("<div")
            && attr(tag, "class").is_some_and(|c| c.split(' ').any(|c| c == "row"))
        {
            flush(&mut row, &mut items, row_only);
            let class = attr(tag, "class").unwrap_or("");
            let when = when_of_class(class);
            row_only = Only::of_class(class);
            let hidden = tag.contains(" hidden") && when.is_none() && row_only.is_none();
            row = (!hidden).then(|| {
                (
                    "",
                    leak_unescape(attr(tag, "title").unwrap_or("")),
                    attr(tag, "data-jump"),
                    when,
                    Vec::new(),
                )
            });
        } else if tag.starts_with("<label")
            && attr(tag, "class").is_some_and(|c| c.split(' ').any(|c| c == "schemeColor"))
        {
            flush(&mut row, &mut items, row_only);
            row_only = None;
            let label = html[tag_end..end]
                .find("<span>")
                .and_then(|q| text_after(html, tag_end + q, "<span>"))
                .unwrap_or("");
            row = Some((
                leak_unescape(label),
                leak_unescape(attr(tag, "title").unwrap_or("")),
                None,
                None,
                Vec::new(),
            ));
        } else if tag.starts_with("<span") && attr(tag, "class") == Some("rowLabel") {
            // The label's text without its tags (the Timeline tab's labels start with the marker's icon).
            if let (Some(r), Some(close)) = (row.as_mut(), html[tag_end..end].find("</span>")) {
                let inner = &html[tag_end..tag_end + close];
                let mut text = String::new();
                let mut in_tag = false;
                for ch in inner.chars() {
                    match ch {
                        '<' => in_tag = true,
                        '>' => in_tag = false,
                        c if !in_tag => text.push(c),
                        _ => {}
                    }
                }
                r.0 = leak_unescape(Box::leak(text.trim().to_owned().into_boxed_str()));
            }
        } else if tag.starts_with("<input") || tag.starts_with("<select") {
            let id = attr(tag, "id").unwrap_or("");
            let control = if id == "jd" {
                Some(Control::JumpDistance)
            } else if !is_setting(id) || NATIVE_LATER.iter().any(|(k, _)| *k == id) {
                None
            } else if tag.starts_with("<select") {
                let close = html[s..end].find("</select>").map_or(end, |e| s + e);
                let mut options = Vec::new();
                let mut o = tag_end;
                while let Some(q) = html[o..close].find("<option") {
                    let os = o + q;
                    let oe = html[os..close].find('>').map_or(close, |e| os + e + 1);
                    let value = attr(&html[os..oe], "value").unwrap_or("");
                    let text = text_after(html, os, ">").unwrap_or("");
                    options.push((value, leak_unescape(text)));
                    o = oe;
                }
                Some(Control::Select { key: id, options })
            } else {
                match attr(tag, "type") {
                    Some("checkbox") => Some(Control::Check(id)),
                    Some("color") => Some(Control::Color(id)),
                    Some("range") => {
                        let n = |k: &str, d: f64| {
                            attr(tag, k).and_then(|v| v.parse().ok()).unwrap_or(d)
                        };
                        Some(Control::Range {
                            key: id,
                            min: n("min", 0.0),
                            max: n("max", 100.0),
                            step: n("step", 1.0),
                        })
                    }
                    _ => None,
                }
            };
            if let (Some(c), Some(r)) = (control, row.as_mut()) {
                r.4.push(c);
            }
        }
        i = tag_end;
    }
    flush(&mut row, &mut items, row_only);
    if keep_all {
        return items;
    }
    let mut kept = Vec::new();
    let mut keep = true;
    for (k, it) in items.iter().enumerate() {
        if let Item::Header(_) = it {
            let section = items[k + 1..]
                .iter()
                .take_while(|i| !matches!(i, Item::Header(_)));
            keep = section.clone().any(|i| {
                matches!(
                    i,
                    Item::Row { .. }
                        | Item::Hint {
                            mod_tab: Some(_),
                            ..
                        }
                )
            });
        }
        if keep {
            kept.push(it.clone());
        }
    }
    kept
}
