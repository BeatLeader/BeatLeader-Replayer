//! The settings panel's tabs, read from web/index.html's settings panes at startup (the markup stays the one source):
//! each tab's button, its sections and rows with their controls. Rows whose setting the app lacks are left out; the
//! page's own widgets (the HitScoreVisualizer editor, the files' buttons, the gradient fields) are not rows here.

use std::sync::OnceLock;

const INDEX_HTML: &str = include_str!("../../../../web/index.html");

/// Settings whose feature the app lacks (their rows hidden), with what each waits for.
pub const NATIVE_LATER: [(&str, &str); 4] = [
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
pub enum Control {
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
    /// The jump distance slider (not a setting).
    Jd,
    /// A highlight row's mode select (off / color / gradient), then the colour (`<key>Color`) or the gradient's swatch
    /// (`<key>Gradient`).
    HlPaint {
        key: &'static str,
        options: Vec<(&'static str, &'static str)>,
    },
}

/// When a row the page's scripts show by another setting shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum When {
    /// While the switch is off / on.
    Switch(&'static str, bool),
    /// While the select's value is one of `values` (`among`), or none of them (not `among`).
    Value {
        key: &'static str,
        values: &'static [&'static str],
        among: bool,
    },
}

impl When {
    pub fn shows(&self, truthy: &dyn Fn(&str) -> bool, is: &dyn Fn(&str, &str) -> bool) -> bool {
        match *self {
            When::Switch(key, on) => truthy(key) == on,
            When::Value { key, values, among } => values.iter().any(|v| is(key, v)) == among,
        }
    }
}

/// The Map view tab's rows and hints by the kind of view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Only {
    /// .mapViewPreviewOnly: in the map preview.
    Preview,
    /// .mapViewZenOnly: in the map preview while its Notes choice is Zen Mode.
    Zen,
    /// .mapViewReplayOnly: in a replay inside the map view.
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

    /// `preview`: the load is a map preview; `zen`: its Notes choice is Zen Mode.
    pub fn shows(&self, preview: bool, zen: bool) -> bool {
        match self {
            Only::Preview => preview,
            Only::Zen => preview && zen,
            Only::Replay => !preview,
        }
    }
}

/// The trail types the styled trails draw (their "Trail length" is trailLength, the game trail's gameTrailLength).
const TRAIL_STYLES: [&str; 3] = ["dim", "timeDependence", "slim"];

/// A row's condition by its classes (camera.js and viewer.js select the rows by them).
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

#[derive(Clone, Debug)]
pub enum Item {
    Header(&'static str),
    /// `jump`: shown for that jump type only.
    Row {
        label: &'static str,
        tip: &'static str,
        jump: Option<&'static str>,
        when: Option<When>,
        only: Option<Only>,
        controls: Vec<Control>,
    },
    /// A hand-built tab's own widgets at this place ([`hand_built`]).
    Special(&'static str),
    /// A pane's static hint (`<p class="hint">` without an id: the dynamic ones are the app's own). `mod_tab`: shown only
    /// while that tab is (`data-mod`).
    Hint {
        segs: Vec<HintSeg>,
        mod_tab: Option<&'static str>,
        only: Option<Only>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct HintSeg {
    pub text: &'static str,
    pub bold: bool,
    pub goto: Option<&'static str>,
}

/// A hint's inner markup as parts: text, `<b>` bold, `<button ... data-goto="tab">label</button>` links; other tags'
/// text kept as it is.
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
                goto = attr(tag, "data-goto");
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
pub struct Pane {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
    pub items: Vec<Item>,
}

fn attr(tag: &'static str, name: &str) -> Option<&'static str> {
    let pat = format!(" {name}=\"");
    let at = tag.find(&pat)? + pat.len();
    let end = tag[at..].find('"')? + at;
    Some(&tag[at..end])
}

/// The text between `open` (after `from`) and the next '<'.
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

/// index.html's settings panes (parsed once).
pub fn panes(is_setting: &dyn Fn(&str) -> bool) -> &'static [Pane] {
    static PANES: OnceLock<Vec<Pane>> = OnceLock::new();
    PANES.get_or_init(|| parse(INDEX_HTML, is_setting))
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
        let id = attr(tag, "data-tab").unwrap_or("");
        let icon = tag.find("fa-").map_or("", |i| {
            let s = &tag[i + 3..];
            &s[..s.find(['"', ' ']).unwrap_or(s.len())]
        });
        let label = text_after(html, start, "<span>").unwrap_or("");
        out.push(Pane {
            id,
            label: leak_unescape(label),
            icon,
            items: Vec::new(),
        });
        at = end;
    }
    for pane in out.iter_mut() {
        let Some((body_start, body_end)) = pane_body(html, pane.id) else {
            continue;
        };
        // The Colors and Environment tabs have widgets of their own.
        pane.items = if pane.id == "colors" || pane.id == "environment" {
            compose(
                pane.id,
                parse_pane(html, body_start, body_end, is_setting, true),
            )
        } else {
            parse_pane(html, body_start, body_end, is_setting, false)
        };
    }
    out
}

/// The colour cells (`<label>` tags starting with `open`) in INDEX_HTML[start..end], in the page's order: the input's id,
/// the label, the title, whether it is a lights colour (.lightsColor).
fn colour_cells(
    start: usize,
    end: usize,
    open: &str,
) -> Vec<(&'static str, &'static str, &'static str, bool)> {
    let html = INDEX_HTML;
    let mut out = Vec::new();
    let mut at = start;
    while let Some(p) = html[at..end].find(open) {
        let s = at + p;
        let tag_end = html[s..end].find('>').map_or(end, |e| s + e + 1);
        let close = html[s..end].find("</label>").map_or(end, |e| s + e);
        let inner = &html[tag_end..close];
        let key = inner
            .find("<input")
            .and_then(|i| attr(&inner[i..], "id"))
            .unwrap_or("");
        let label = text_after(html, tag_end, "<span>").unwrap_or("");
        let lights = attr(&html[s..tag_end], "class")
            .is_some_and(|c| c.split(' ').any(|c| c == "lightsColor"));
        out.push((
            key,
            leak_unescape(label),
            leak_unescape(attr(&html[s..tag_end], "title").unwrap_or("")),
            lights,
        ));
        at = close;
    }
    out
}

/// The Colors tab's player's colours (#profileColors): key, label, title.
pub fn profile_cells() -> &'static [(&'static str, &'static str, &'static str)] {
    static CELLS: OnceLock<Vec<(&'static str, &'static str, &'static str)>> = OnceLock::new();
    CELLS.get_or_init(|| {
        let html = INDEX_HTML;
        let Some(start) = html.find("<div id=\"profileColors\"") else {
            return Vec::new();
        };
        let end = html[start..]
            .find("id=\"profileColorsNote\"")
            .map_or(html.len(), |e| start + e);
        colour_cells(start, end, "<label class=\"schemeColor profileColor\"")
            .into_iter()
            .map(|(k, l, t, _)| (k, l, t))
            .collect()
    })
}

/// The Colors tab's scheme colours (#colorOverrideDetails .schemeGrid): key, label, title, lights (dimmed for Notes only).
pub fn scheme_cells() -> &'static [(&'static str, &'static str, &'static str, bool)] {
    static CELLS: OnceLock<Vec<(&'static str, &'static str, &'static str, bool)>> = OnceLock::new();
    CELLS.get_or_init(|| {
        let html = INDEX_HTML;
        let Some(details) = html.find("<div id=\"colorOverrideDetails\"") else {
            return Vec::new();
        };
        let Some(g) = html[details..]
            .find("<div class=\"schemeGrid\"")
            .map(|g| details + g)
        else {
            return Vec::new();
        };
        let end = html[g..].find("</div>").map_or(html.len(), |e| g + e);
        colour_cells(g, end, "<label class=\"schemeColor")
    })
}

/// A pane's markup: the section's body (after its tag, before `</section>`).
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

/// A hand-built tab's items (Map view, Camera, Audio): the page's sections and rows, every section kept, with the tab's
/// own widgets ([`Item::Special`]) at their place in the markup.
pub fn hand_built(id: &str) -> &'static [Item] {
    static MAP_VIEW: OnceLock<Vec<Item>> = OnceLock::new();
    static CAMERA: OnceLock<Vec<Item>> = OnceLock::new();
    static AUDIO: OnceLock<Vec<Item>> = OnceLock::new();
    let (cell, id) = match id {
        "mapview" => (&MAP_VIEW, "mapview"),
        "camera" => (&CAMERA, "camera"),
        "audio" => (&AUDIO, "audio"),
        _ => return &[],
    };
    cell.get_or_init(|| {
        let defaults = bsr_shell::settings::panel_defaults(true);
        let is_setting = |k: &str| defaults.iter().any(|(d, _)| d == k);
        let Some((s, e)) = pane_body(INDEX_HTML, id) else {
            return Vec::new();
        };
        compose(id, parse_pane(INDEX_HTML, s, e, &is_setting, true))
    })
}

fn compose(id: &str, items: Vec<Item>) -> Vec<Item> {
    let mut out = Vec::new();
    let mut section: &'static str = "";
    for it in items {
        match &it {
            Item::Header(t) => {
                let t: &'static str = *t;
                // The previous section's own widgets at its end.
                if id == "mapview" && section == "Your maps" {
                    out.push(Item::Special("mapview-folder"));
                }
                section = t;
                out.push(it);
                match (id, t) {
                    ("mapview", "Notes") => out.push(Item::Special("mapview-notes")),
                    ("camera", "Camera") => out.push(Item::Special("camera-modes")),
                    ("audio", "Volume") => out.push(Item::Special("audio-volume")),
                    ("environment", "Parts") => out.push(Item::Special("environment-parts")),
                    _ => {}
                }
            }
            // The scheme colours' grid in place of their rows (at the first).
            Item::Row { controls, .. }
                if id == "colors"
                    && matches!(controls.as_slice(), [Control::Color(k)] if scheme_cells().iter().any(|c| c.0 == *k)) =>
            {
                if !out
                    .iter()
                    .any(|i| matches!(i, Item::Special("colors-scheme")))
                {
                    out.push(Item::Special("colors-scheme"));
                }
            }
            Item::Hint { .. } if id == "colors" && section == "Player's colors" => {
                out.push(it);
                out.push(Item::Special("colors-profile"));
            }
            Item::Row { controls, .. }
                if id == "audio"
                    && controls.iter().any(|c| {
                        matches!(
                            c,
                            Control::Select {
                                key: "hitSoundChoice",
                                ..
                            }
                        )
                    }) =>
            {
                out.push(it);
                out.push(Item::Special("audio-custom-sound"));
            }
            _ => out.push(it),
        }
    }
    if id == "mapview" && section == "Your maps" {
        out.push(Item::Special("mapview-folder"));
    }
    if id == "colors" {
        out.push(Item::Special("colors-reset"));
    }
    out
}

/// The settings a hand-built tab's own widgets stand for (their section's Reset sets them back).
pub fn special_keys(name: &str) -> &'static [&'static str] {
    match name {
        "audio-volume" => &[
            "volumeMixed",
            "volume",
            "musicMix",
            "hitSoundMix",
            "soundDelay",
        ],
        _ => &[],
    }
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
    // The row being read: label, tooltip, jump type, condition, controls.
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
            // A highlight row's mode and colour make one paint control.
            if let [Control::Select { key, options }, Control::Color(c)] = controls.as_slice() {
                if key.starts_with("hl") && *c == format!("{key}Color") {
                    controls = vec![Control::HlPaint {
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
                    mod_tab: attr(tag, "data-mod"),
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
            // A conditional row may be hidden in the markup; other hidden rows are left out.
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
            // A scheme colour: its label after the input.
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
                Some(Control::Jd)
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
    // A section without rows is dropped with its hints, unless it holds map mods' links (shown on Cinema / Chroma maps).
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

#[cfg(test)]
mod tests {
    #[test]
    fn reads_the_page_panes() {
        let defaults = bsr_shell::settings::defaults(true);
        let is_setting = |k: &str| defaults.iter().any(|(d, _)| d == k);
        let panes = super::parse(super::INDEX_HTML, &is_setting);
        let ids: Vec<&str> = panes.iter().map(|p| p.id).collect();
        for t in [
            "player",
            "notes",
            "sabers",
            "graphics",
            "environment",
            "colors",
            "hitscores",
            "camera",
            "audio",
            "playback",
            "timeline",
        ] {
            assert!(ids.contains(&t), "{t}: {ids:?}");
        }
        let rows = |id: &str| {
            panes
                .iter()
                .find(|p| p.id == id)
                .unwrap()
                .items
                .iter()
                .filter(|i| matches!(i, super::Item::Row { .. }))
                .count()
        };
        assert!(
            rows("player") >= 4
                && rows("notes") >= 8
                && rows("timeline") >= 7
                && rows("colors") >= 5,
            "player {} notes {} timeline {} colors {}",
            rows("player"),
            rows("notes"),
            rows("timeline"),
            rows("colors")
        );
        let player = panes.iter().find(|p| p.id == "player").unwrap();
        assert!(player.items.iter().any(|i| matches!(i, super::Item::Row { controls, .. } if matches!(controls[0], super::Control::Select { key: "noteJumpType", .. }))));
        assert_eq!(player.label, "Player");
        assert_eq!(player.icon, "gamepad");
        // The Colors tab: the player's colours after their section's hint, Reset colors at the end.
        let colors = &panes.iter().find(|p| p.id == "colors").unwrap().items;
        let at = colors
            .iter()
            .position(|i| matches!(i, super::Item::Special("colors-profile")))
            .unwrap();
        assert!(
            matches!(colors[at - 1], super::Item::Hint { .. })
                && matches!(colors[at - 2], super::Item::Header("Player's colors"))
        );
        assert!(matches!(
            colors.last(),
            Some(super::Item::Special("colors-reset"))
        ));
        // The scheme colours as the page's grid, lights marked.
        assert!(colors
            .iter()
            .any(|i| matches!(i, super::Item::Special("colors-scheme"))));
        let scheme = super::scheme_cells();
        assert_eq!(
            scheme.iter().map(|c| (c.0, c.3)).collect::<Vec<_>>(),
            [
                ("saberAColor", false),
                ("saberBColor", false),
                ("wallColor", false),
                ("redEventColor", true),
                ("blueEventColor", true),
                ("environment0BoostColor", true),
                ("environment1BoostColor", true)
            ]
        );
        assert!(!colors.iter().any(|i| matches!(i, super::Item::Row { controls, .. } if matches!(controls.as_slice(), [super::Control::Color("saberAColor")]))));
        let cells = super::profile_cells();
        assert_eq!(
            cells.iter().map(|c| c.0).collect::<Vec<_>>(),
            [
                "leftSaberColor",
                "rightSaberColor",
                "obstaclesColor",
                "environmentColor0",
                "environmentColor1",
                "environmentColorW",
                "environmentColor0Boost",
                "environmentColor1Boost",
                "environmentColorWBoost"
            ]
        );
        assert_eq!(
            (cells[0].1, cells[0].2),
            ("Left saber", "Left saber (saber A)")
        );
        for c in cells {
            assert!(
                bsr_shell::settings_apply::PROFILE_KEYS.contains(&c.0),
                "{c:?}"
            );
        }
    }

    /// The text after a tab link (and after a bold part) is plain again.
    #[test]
    fn hint_parts_end_with_their_tags() {
        let segs = super::hint_segs(
            r#"Scroll; "Mouse wheel seeks" in <button type="button" class="linkButton inlineLink" data-goto="playback">Playback</button> turns it <b>off</b>."#,
        );
        let parts: Vec<(&str, bool, Option<&str>)> =
            segs.iter().map(|s| (s.text, s.bold, s.goto)).collect();
        assert_eq!(
            parts,
            [
                ("Scroll; \"Mouse wheel seeks\" in ", false, None),
                ("Playback", false, Some("playback")),
                (" turns it ", false, None),
                ("off", true, None),
                (".", false, None)
            ]
        );
    }

    /// The Sabers tab's trail rows by the trail type: one "Trail length" (gameTrailLength or trailLength), never both.
    #[test]
    fn shows_the_trail_rows_by_type() {
        use super::{Control, Item};
        let defaults = bsr_shell::settings::defaults(true);
        let is_setting = |k: &str| defaults.iter().any(|(d, _)| d == k);
        let panes = super::parse(super::INDEX_HTML, &is_setting);
        let sabers = &panes.iter().find(|p| p.id == "sabers").unwrap().items;
        let key = |c: &Control| match c {
            Control::Check(k)
            | Control::Color(k)
            | Control::Range { key: k, .. }
            | Control::Select { key: k, .. }
            | Control::HlPaint { key: k, .. } => *k,
            Control::Jd => "jd",
        };
        // The label and the first control's key of each row shown with this trail type.
        let shown = |trail: &str| -> Vec<(&'static str, &'static str)> {
            sabers
                .iter()
                .filter_map(|i| match i {
                    Item::Row {
                        label,
                        when,
                        controls,
                        ..
                    } if when.is_none_or(|w| {
                        w.shows(&|_| false, &|k, v| k == "trailType" && v == trail)
                    }) =>
                    {
                        Some((*label, key(&controls[0])))
                    }
                    _ => None,
                })
                .collect()
        };
        for (trail, length, intensity, width, td) in [
            ("bright", Some("gameTrailLength"), true, true, false),
            ("dim", Some("trailLength"), false, true, false),
            ("timeDependence", Some("trailLength"), false, true, true),
            ("slim", Some("trailLength"), false, true, false),
            ("none", None, false, false, false),
        ] {
            let rows = shown(trail);
            let lengths: Vec<&str> = rows
                .iter()
                .filter(|r| r.0 == "Trail length")
                .map(|r| r.1)
                .collect();
            assert_eq!(
                lengths,
                length.into_iter().collect::<Vec<_>>(),
                "{trail}: {rows:?}"
            );
            assert_eq!(
                rows.iter().any(|r| r.1 == "saberTrailIntensity"),
                intensity,
                "{trail}: {rows:?}"
            );
            assert_eq!(
                rows.iter().any(|r| r.1 == "trailWidth"),
                width,
                "{trail}: {rows:?}"
            );
            assert_eq!(
                rows.iter()
                    .filter(|r| r.1 == "goodTdColor" || r.1 == "badTdColor")
                    .count(),
                if td { 2 } else { 0 },
                "{trail}: {rows:?}"
            );
            for k in ["trailType", "tipTrail", "saberWidth"] {
                assert!(rows.iter().any(|r| r.1 == k), "{trail} {k}: {rows:?}");
            }
        }
    }

    /// The Map view tab's Notes section by the kind of view; the Player tab's Objects switches.
    #[test]
    fn zen_rows_and_objects() {
        use super::{Control, Item, Only};
        let map = super::hand_built("mapview");
        let notes: Vec<&Item> = map
            .iter()
            .skip(1)
            .take_while(|i| !matches!(i, Item::Header(_)))
            .collect();
        let kinds: Vec<String> = notes
            .iter()
            .map(|i| match i {
                Item::Special(n) => format!("special {n}"),
                Item::Hint { only, .. } => format!("hint {only:?}"),
                Item::Row { only, controls, .. } => format!(
                    "row {only:?} {:?}",
                    controls.first().map(|c| matches!(
                        c,
                        Control::Select {
                            key: "zenWalls",
                            ..
                        }
                    ))
                ),
                Item::Header(h) => format!("header {h}"),
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "special mapview-notes",
                "hint Some(Preview)",
                "row Some(Zen) Some(true)",
                "hint Some(Zen)",
                "hint Some(Replay)"
            ]
        );
        assert!(
            Only::Zen.shows(true, true)
                && !Only::Zen.shows(true, false)
                && !Only::Zen.shows(false, true)
        );
        assert!(
            Only::Preview.shows(true, false)
                && !Only::Preview.shows(false, false)
                && Only::Replay.shows(false, false)
        );
        let defaults = bsr_shell::settings::panel_defaults(true);
        let is_setting = |k: &str| defaults.iter().any(|(d, _)| d == k);
        let panes = super::parse(super::INDEX_HTML, &is_setting);
        let player = &panes.iter().find(|p| p.id == "player").unwrap().items;
        let at = player
            .iter()
            .position(|i| matches!(i, Item::Header("Objects")))
            .expect("the Objects section");
        let keys: Vec<&str> = player[at + 1..]
            .iter()
            .take_while(|i| !matches!(i, Item::Header(_)))
            .filter_map(|i| match i {
                Item::Row { controls, .. } => match controls.as_slice() {
                    [Control::Check(k)] => Some(*k),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        assert_eq!(keys, bsr_shell::query::OBJECT_KINDS.map(|k| k.1));
    }

    #[test]
    fn composes_the_hand_built_tabs() {
        use super::{Control, Item};
        let heads = |items: &[Item]| {
            items
                .iter()
                .filter_map(|i| {
                    if let Item::Header(t) = i {
                        Some(*t)
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>()
        };
        let keys = |items: &[Item]| {
            items
                .iter()
                .flat_map(|i| {
                    if let Item::Row { controls, .. } = i {
                        controls.iter().map(|c| format!("{c:?}")).collect()
                    } else {
                        Vec::new()
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        let camera = super::hand_built("camera");
        assert_eq!(
            heads(camera),
            [
                "Camera",
                "First person",
                "Top camera",
                "Right camera",
                "Back camera"
            ]
        );
        assert!(matches!(camera[1], Item::Special("camera-modes")));
        let k = keys(camera);
        for key in [
            "savedCameraDefault",
            "fov",
            "cameraZPosition",
            "cameraXRotation",
            "cameraUprightTilt",
            "forceForwardLookDirection",
            "saveFpvToggle",
            "orthographicBackPanY",
        ] {
            assert!(k.contains(&format!("\"{key}\"")), "{key}: {k}");
        }
        assert!(camera.iter().any(|i| matches!(
            i,
            Item::Row {
                when: Some(super::When::Switch("forceForwardLookDirection", true)),
                ..
            }
        )));
        let audio = super::hand_built("audio");
        assert_eq!(heads(audio), ["Volume", "Hit sounds", "Speed"]);
        assert!(matches!(audio[1], Item::Special("audio-volume")));
        let choice = audio
            .iter()
            .find_map(|i| {
                if let Item::Row { controls, .. } = i {
                    controls.iter().find_map(|c| {
                        if let Control::Select {
                            key: "hitSoundChoice",
                            options,
                        } = c
                        {
                            Some(options.clone())
                        } else {
                            None
                        }
                    })
                } else {
                    None
                }
            })
            .unwrap();
        // The Custom choice with its file row right after.
        assert!(
            choice.len() == 9 && choice.last() == Some(&("custom", "Custom")),
            "{choice:?}"
        );
        let at = audio.iter().position(|i| matches!(i, Item::Row { controls, .. } if controls.iter().any(|c| matches!(c, Control::Select { key: "hitSoundChoice", .. })))).unwrap();
        assert!(matches!(audio[at + 1], Item::Special("audio-custom-sound")));
        assert!(keys(audio).contains("\"realHitsounds\""));
        let map = super::hand_built("mapview");
        assert_eq!(heads(map), ["Notes", "Seeking", "Bookmarks", "Your maps"]);
        assert!(
            matches!(map[1], Item::Special("mapview-notes"))
                && matches!(map.last(), Some(Item::Special("mapview-folder")))
        );
        assert!(
            map.iter().any(|i| matches!(i, Item::Hint { .. }))
                && keys(map).contains("\"mapBookmarks\"")
        );
    }
}
