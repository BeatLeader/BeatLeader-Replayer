//! The Hit scores tab's editor without the DOM: web/hsv-builder.js and the pure parts of hsv-editor.js /
//! hit-scores-ui.js. HitScoreVisualizer: github.com/ErisApps/HitScoreVisualizer (MIT, (c) 2020 Eris).
//!
//! Configs stay HSV JSON, edited in place as the page edits its objects: every operation writes only HSV's own
//! fields, so what is built loads, migrates and validates as any config does.

use crate::hsv::{self, Details};
use bsr_shell_core::json::{js_number, js_parse_int, js_to_fixed, obj_remove, obj_set, Json};
use bsr_shell_core::json::js_round;

/// JS Number(v); None is undefined.
pub fn to_number(v: Option<&Json>) -> f64 {
    match v {
        None => f64::NAN,
        Some(Json::Null) => 0.0,
        Some(Json::Bool(b)) => f64::from(u8::from(*b)),
        Some(Json::Num(n)) => *n,
        Some(Json::Str(s)) => {
            let t = s.trim();
            if t.is_empty() {
                0.0
            } else if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                if !h.is_empty() && h.bytes().all(|c| c.is_ascii_hexdigit()) { js_parse_int(h, 16) } else { f64::NAN }
            } else if t == "Infinity" || t == "+Infinity" {
                f64::INFINITY
            } else if t == "-Infinity" {
                f64::NEG_INFINITY
            } else if t.bytes().all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-')) {
                t.parse().unwrap_or(f64::NAN)
            } else {
                f64::NAN
            }
        }
        Some(Json::Arr(a)) if a.is_empty() => 0.0,
        Some(Json::Arr(a)) if a.len() == 1 => to_number(Some(&Json::Str(a[0].to_js_string()))),
        Some(_) => f64::NAN,
    }
}

/// JS Math.min / Math.max: NaN wins.
fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.min(b) }
}
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() { f64::NAN } else { a.max(b) }
}

/// Number(v.toFixed(d)).
fn fixed_num(v: f64, d: usize) -> f64 {
    if !v.is_finite() {
        return v;
    }
    js_to_fixed(v, d).parse().unwrap_or(v)
}

fn threshold(x: &Json) -> f64 {
    to_number(x.get("threshold"))
}

fn set(x: &mut Json, key: &str, v: Json) {
    if let Json::Obj(o) = x {
        obj_set(o, key, v);
    }
}

fn list_mut<'a>(json: &'a mut Json, key: &str) -> Option<&'a mut Vec<Json>> {
    let Json::Obj(o) = json else { return None };
    match o.iter_mut().find(|(k, _)| k == key) {
        Some((_, Json::Arr(a))) => Some(a),
        _ => None,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// Literal text, line feeds included.
    Text(String),
    /// A format token's letter ('' at the text's end; unknown letters kept).
    Tok(String),
    /// A TextMesh Pro tag, verbatim.
    Tag(String),
}

impl Item {
    pub fn kind(&self) -> &'static str {
        match self {
            Item::Text(_) => "text",
            Item::Tok(_) => "tok",
            Item::Tag(_) => "tag",
        }
    }
    pub fn value(&self) -> &str {
        match self {
            Item::Text(v) | Item::Tok(v) | Item::Tag(v) => v,
        }
    }
}

/// 'format': every token; 'td': %t %% %n; 'plain': no tokens, '%' literal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ctx {
    Format,
    Td,
    Plain,
}

impl Ctx {
    pub fn of(name: &str) -> Ctx {
        match name {
            "format" => Ctx::Format,
            "td" => Ctx::Td,
            _ => Ctx::Plain,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Ctx::Format => "format",
            Ctx::Td => "td",
            Ctx::Plain => "plain",
        }
    }
    pub fn tokens(self) -> Vec<&'static str> {
        match self {
            Ctx::Format => TOKENS.iter().map(|t| t.0).collect(),
            Ctx::Td => vec!["t", "n", "%"],
            Ctx::Plain => Vec::new(),
        }
    }
}

/// (letter, label, hint).
pub const TOKENS: [(&str, &str, &str); 13] = [
    ("s", "total score", "The cut score (up to 115; 85 for chain heads, 20 for chain links)"),
    ("b", "before-cut points", "Points for the swing before the cut (0-70)"),
    ("c", "center points", "Points for cutting near the center (0-15)"),
    ("a", "after-cut points", "Points for the swing after the cut (0-30)"),
    ("p", "score %", "The cut score as a percent of the maximum"),
    ("t", "time dependency", "How much the cut depended on its timing (0 = not at all), scaled as set under Timing"),
    ("B", "before-cut judgment", "The text of the before-cut region the swing's points fall in"),
    ("C", "center judgment", "The text of the center region the points fall in"),
    ("A", "after-cut judgment", "The text of the after-cut region the points fall in"),
    ("T", "time dependency judgment", "The text of the time dependency region the cut falls in"),
    ("d", "direction arrow", "An arrow from the cut line toward the note's center"),
    ("n", "line break", "Starts a new line"),
    ("%", "% sign", "A percent sign"),
];

pub fn token(letter: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    TOKENS.iter().find(|t| t.0 == letter)
}

pub fn parse(text: &str, ctx: Ctx) -> Vec<Item> {
    let mut items = Vec::new();
    let tokens = ctx != Ctx::Plain;
    let mut buf = String::new();
    let s: Vec<char> = text.chars().collect();
    // The page measures the tag length in UTF-16 units.
    let u16_len = |a: usize, b: usize| s[a..b].iter().map(|c| c.len_utf16()).sum::<usize>();
    let mut i = 0;
    while i < s.len() {
        let ch = s[i];
        if tokens && ch == '%' {
            if !buf.is_empty() {
                items.push(Item::Text(std::mem::take(&mut buf)));
            }
            items.push(Item::Tok(s.get(i + 1).map_or_else(String::new, |c| c.to_string())));
            i += 2;
            continue;
        }
        if ch == '<' {
            let end = s[i + 1..].iter().position(|&c| c == '>').map(|p| p + i + 1);
            let next = s[i + 1..].iter().position(|&c| c == '<').map(|p| p + i + 1);
            if let Some(end) = end {
                if next.is_none_or(|n| n > end) && u16_len(i, end) <= 128 {
                    if !buf.is_empty() {
                        items.push(Item::Text(std::mem::take(&mut buf)));
                    }
                    items.push(Item::Tag(s[i..=end].iter().collect()));
                    i = end + 1;
                    continue;
                }
            }
        }
        buf.push(ch);
        i += 1;
    }
    if !buf.is_empty() {
        items.push(Item::Text(buf));
    }
    items
}

pub fn serialize(items: &[Item], ctx: Ctx) -> String {
    let tokens = ctx != Ctx::Plain;
    items
        .iter()
        .map(|it| match it {
            Item::Tok(v) => format!("%{v}"),
            Item::Tag(v) => v.clone(),
            Item::Text(v) if tokens => v.replace('%', "%%"),
            Item::Text(v) => v.clone(),
        })
        .collect()
}

/// `name` is lower case; `<#..>` is 'color'.
#[derive(Clone, Debug, PartialEq)]
pub struct TagInfo {
    pub name: String,
    pub value: Option<String>,
    pub close: bool,
}

pub fn tag_info(raw: &str) -> TagInfo {
    let chars: Vec<char> = raw.chars().collect();
    let body: String = if chars.len() >= 2 { chars[1..chars.len() - 1].iter().collect() } else { String::new() };
    if body.starts_with('#') {
        return TagInfo { name: "color".into(), value: Some(body), close: false };
    }
    let close = body.starts_with('/');
    // /^\/?([a-zA-Z-]+)\s*(?:=\s*"?([^">\s]*)"?)?/
    let b: Vec<char> = body.chars().collect();
    let mut i = usize::from(close);
    let start = i;
    while i < b.len() && (b[i].is_ascii_alphabetic() || b[i] == '-') {
        i += 1;
    }
    if i == start {
        return TagInfo { name: body.to_lowercase(), value: None, close };
    }
    let name: String = b[start..i].iter().collect::<String>().to_ascii_lowercase();
    while i < b.len() && b[i].is_whitespace() {
        i += 1;
    }
    let mut value = None;
    if i < b.len() && b[i] == '=' {
        i += 1;
        while i < b.len() && b[i].is_whitespace() {
            i += 1;
        }
        if i < b.len() && b[i] == '"' {
            i += 1;
        }
        let v0 = i;
        while i < b.len() && !matches!(b[i], '"' | '>') && !b[i].is_whitespace() {
            i += 1;
        }
        value = Some(b[v0..i].iter().collect());
    }
    TagInfo { name, value, close }
}

const STYLE_TAGS: [(&str, &str); 23] = [
    ("b", "Bold"),
    ("i", "Italic"),
    ("u", "Underline"),
    ("s", "Strikethrough"),
    ("size", "Size"),
    ("color", "Color"),
    ("alpha", "Transparency"),
    ("mark", "Highlight"),
    ("sup", "Superscript"),
    ("sub", "Subscript"),
    ("voffset", "Raised"),
    ("cspace", "Letter spacing"),
    ("line-height", "Line height"),
    ("lowercase", "Lowercase"),
    ("uppercase", "Uppercase"),
    ("allcaps", "Capitals"),
    ("smallcaps", "Small capitals"),
    ("mspace", "Monospace"),
    ("width", "Width"),
    ("align", "Alignment"),
    ("rotate", "Rotate"),
    ("scale", "Stretch"),
    ("br", "Line break"),
];

pub fn label(it: &Item) -> String {
    match it {
        Item::Tok(v) => token(v).map_or_else(|| format!("%{v}"), |t| t.1.to_owned()),
        Item::Text(v) => v.replace('\n', "↵"),
        Item::Tag(v) => {
            let t = tag_info(v);
            let name = STYLE_TAGS.iter().find(|s| s.0 == t.name).map_or_else(|| format!("<{}>", t.name), |s| s.1.to_owned());
            let value = t.value.as_deref().filter(|v| !v.is_empty());
            if t.close {
                format!("end {}", name.to_lowercase())
            } else if let (Some(v), "alpha") = (value, t.name.as_str()) {
                let rest: String = v.chars().skip(1).collect();
                format!("{name} {}%", js_number(js_round((1.0 - js_parse_int(&rest, 16) / 255.0) * 100.0)))
            } else if let (Some(v), "size") = (value, t.name.as_str()) {
                format!("{name} {v}")
            } else {
                name
            }
        }
    }
}

/// The matching tag of the one at `i` (same name, nesting counted), -1 when none.
pub fn partner(items: &[Item], i: usize) -> isize {
    let Item::Tag(v) = &items[i] else { return -1 };
    let t = tag_info(v);
    let mut depth = 0;
    if t.close {
        for k in (0..i).rev() {
            let Item::Tag(w) = &items[k] else { continue };
            let u = tag_info(w);
            if u.name != t.name {
                continue;
            }
            if u.close {
                depth += 1;
            } else if depth == 0 {
                return k as isize;
            } else {
                depth -= 1;
            }
        }
        return -1;
    }
    for (k, item) in items.iter().enumerate().skip(i + 1) {
        let Item::Tag(w) = item else { continue };
        let u = tag_info(w);
        if u.name != t.name {
            continue;
        }
        if !u.close {
            depth += 1;
        } else if depth == 0 {
            return k as isize;
        } else {
            depth -= 1;
        }
    }
    -1
}

/// `None` (JS null / false) removes the style.
#[derive(Clone, Debug, PartialEq)]
pub enum StyleValue {
    None,
    On,
    Num(f64),
    Str(String),
}

impl StyleValue {
    fn text(&self) -> String {
        match self {
            StyleValue::None => "null".into(),
            StyleValue::On => "true".into(),
            StyleValue::Num(n) => js_number(*n),
            StyleValue::Str(s) => s.clone(),
        }
    }
}

/// (open, close).
pub fn style_tags(style: &str, value: &StyleValue) -> Option<(String, String)> {
    let v = value.text();
    Some(match style {
        "size" => (format!("<size={v}%>"), "</size>".into()),
        "color" => (format!("<color={v}>"), "</color>".into()),
        "alpha" => (format!("<alpha=#{v}>"), "<alpha=#FF>".into()),
        "b" | "i" | "u" | "s" | "sup" | "sub" | "mark" | "uppercase" | "lowercase" => (format!("<{style}>"), format!("</{style}>")),
        _ => return None,
    })
}

/// Items [from, to] are wrapped exactly by the style's pair.
pub fn wrapped_by(items: &[Item], from: usize, to: usize, style: &str) -> bool {
    if from == 0 || to + 1 >= items.len() {
        return false;
    }
    let (Item::Tag(a), Item::Tag(b)) = (&items[from - 1], &items[to + 1]) else { return false };
    let a = tag_info(a);
    if style == "alpha" {
        return a.name == "alpha" && b == "<alpha=#FF>";
    }
    a.name == style && !a.close && partner(items, from - 1) == (to + 1) as isize
}

/// Wraps items [from, to] in the style's tags; a part already wrapped exactly gets the new value (`None` unwraps it).
pub fn apply_style(items: &[Item], from: usize, to: usize, style: &str, value: &StyleValue) -> Vec<Item> {
    let mut out = items.to_vec();
    if wrapped_by(&out, from, to, style) {
        if *value == StyleValue::None {
            out.remove(to + 1);
            out.remove(from - 1);
            return out;
        }
        if let Some((open, close)) = style_tags(style, value) {
            out[from - 1] = Item::Tag(open);
            out[to + 1] = Item::Tag(close);
        }
        return out;
    }
    if *value == StyleValue::None {
        return out;
    }
    if let Some((open, close)) = style_tags(style, value) {
        out.insert((to + 1).min(out.len()), Item::Tag(close));
        out.insert(from.min(out.len()), Item::Tag(open));
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
pub enum StyleState {
    /// A tag without a value.
    On,
    Value(String),
    /// `alpha` back to #FF.
    Unset,
}

/// The styles in effect at item `i`, in the page's object key order.
pub fn styles_at(items: &[Item], i: usize) -> Vec<(String, StyleState)> {
    let mut st: Vec<(String, StyleState)> = Vec::new();
    let put = |st: &mut Vec<(String, StyleState)>, k: &str, v: StyleState| match st.iter_mut().find(|(n, _)| n == k) {
        Some(e) => e.1 = v,
        None => st.push((k.to_owned(), v)),
    };
    for item in items.iter().take(i) {
        let Item::Tag(v) = item else { continue };
        let t = tag_info(v);
        if t.name == "alpha" {
            let keep = t.value.filter(|v| !v.is_empty() && v.to_uppercase() != "#FF");
            put(&mut st, "alpha", keep.map_or(StyleState::Unset, StyleState::Value));
        } else if t.close {
            st.retain(|(n, _)| *n != t.name);
        } else {
            put(&mut st, &t.name, t.value.map_or(StyleState::On, StyleState::Value));
        }
    }
    st
}

pub fn size_at(items: &[Item], i: usize) -> Option<String> {
    styles_at(items, i).into_iter().find(|(k, _)| k == "size").and_then(|(_, v)| match v {
        StyleState::Value(s) => Some(s),
        StyleState::On => Some("true".into()),
        StyleState::Unset => None,
    })
}

/// Removes an item; a tag takes its partner with it.
pub fn remove_item(items: &[Item], i: usize) -> Vec<Item> {
    let mut out = items.to_vec();
    if matches!(out[i], Item::Tag(_)) {
        let p = partner(&out, i);
        if p >= 0 {
            let p = p as usize;
            out.remove(i.max(p));
            out.remove(i.min(p));
            return out;
        }
    }
    out.remove(i);
    out
}

pub fn insert_item(items: &[Item], at: usize, item: Item) -> Vec<Item> {
    let mut out = items.to_vec();
    out.insert(at.min(out.len()), item);
    out
}

/// A score region of a judgment list (thresholds from the highest down).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Region {
    pub index: usize,
    pub from: f64,
    /// Exclusive; the top one ends past `max`.
    pub to: f64,
}

/// Ascending.
pub fn regions(list: &[Json], max: f64) -> Vec<Region> {
    let integer = max.is_finite() && max.fract() == 0.0;
    (0..list.len())
        .rev()
        .map(|i| {
            let from = threshold(&list[i]);
            let to = if i > 0 { threshold(&list[i - 1]) } else { js_max(max, from) + if integer { 1.0 } else { 1e-6 } };
            Region { index: i, from, to }
        })
        .collect()
}

/// The first index from the top whose threshold <= value, -1 for none.
pub fn region_at(list: &[Json], value: f64) -> isize {
    list.iter().position(|x| threshold(x) <= value).map_or(-1, |i| i as isize)
}

fn shallow(list: &[Json]) -> Vec<Json> {
    list.iter().map(|x| if matches!(x, Json::Obj(_)) { x.clone() } else { Json::Obj(Vec::new()) }).collect()
}

/// A copy of region `index` takes [value, its top).
pub fn split_region(list: &[Json], index: usize, value: f64) -> Vec<Json> {
    let mut out = shallow(list);
    let src = threshold(&out[index]);
    if value <= src || (index > 0 && value >= threshold(&out[index - 1])) {
        return out;
    }
    let mut copy = out[index].clone();
    set(&mut copy, "threshold", Json::Num(value));
    let fade = copy.get("fade").is_some_and(Json::truthy);
    if index == 0 && fade {
        set(&mut copy, "fade", Json::Bool(false));
    }
    out.insert(index, copy);
    out
}

/// Kept at least `step` from its neighbours.
pub fn move_threshold(list: &[Json], index: usize, value: f64, step: f64) -> Vec<Json> {
    let mut out = shallow(list);
    let hi = if index > 0 { threshold(&out[index - 1]) - step } else { f64::INFINITY };
    let lo = if index + 1 < out.len() { threshold(&out[index + 1]) + step } else { f64::NEG_INFINITY };
    let mut v = js_min(hi, js_max(lo, value));
    v = if step >= 1.0 { js_round(v) } else { js_round(v / step) * step };
    set(&mut out[index], "threshold", Json::Num(if step >= 1.0 { v } else { fixed_num(v, 6) }));
    out
}

/// The region below grows up to the removed one's top; the top region's fade goes.
pub fn remove_region(list: &[Json], index: usize) -> Vec<Json> {
    let mut out = shallow(list);
    out.remove(index);
    if out.first().and_then(|x| x.get("fade")).is_some_and(Json::truthy) {
        set(&mut out[0], "fade", Json::Bool(false));
    }
    out
}

/// (label, before, center, after).
pub const SAMPLE_CUTS: [(&str, f64, f64, f64); 7] = [
    ("115", 70.0, 15.0, 30.0),
    ("113", 70.0, 13.0, 30.0),
    ("110", 70.0, 12.0, 28.0),
    ("106", 68.0, 10.0, 28.0),
    ("100", 65.0, 9.0, 26.0),
    ("90", 60.0, 8.0, 22.0),
    ("70", 45.0, 5.0, 20.0),
];

/// A sample cut of a total score, its parts in proportion to their maximums.
pub fn sample_at(total: f64, gameplay: &'static str, td: f64) -> Details {
    let a_max = if gameplay == "chainHead" { 0.0 } else { 30.0 };
    let max = 70.0 + 15.0 + a_max;
    let t = js_round(total).clamp(0.0, max);
    let center = js_round(t * 15.0 / max);
    let after = js_round(t * a_max / max);
    sample_details(t - center - after, center, after, gameplay, td)
}

pub fn sample_details(before: f64, center: f64, after: f64, gameplay: &'static str, td: f64) -> Details {
    let max = match gameplay {
        "chainHead" => 85.0,
        "chainLink" => 20.0,
        _ => 115.0,
    };
    let after = if gameplay == "chainHead" { 0.0 } else { after };
    let total = if gameplay == "chainLink" { 20.0 } else { before + center + after };
    let z = td.clamp(0.0, 0.99);
    let r = (1.0 - z * z).sqrt();
    Details { gameplay, before, center, after, total, max, cut_normal: [r * 0.6, r * 0.8, z], note_position: [0.0, 1.0, 0.0], cut_point: [0.04, 1.03, 0.0] }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Fix {
    /// (list, exists): a new list of one region, or one region pushed.
    AddOne(&'static str, bool),
    Merge(&'static str),
    Sort(&'static str),
    StopFade(&'static str),
    Precision,
    Offset,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Problem {
    pub list: &'static str,
    pub message: String,
    pub label: &'static str,
    pub fix: Fix,
}

fn white_region() -> Json {
    Json::Obj(vec![("threshold".into(), Json::Num(0.0)), ("text".into(), Json::str("%s")), ("color".into(), white())])
}

/// What is wrong with a config's JSON, in plain words, each with its fix.
pub fn explain(json: &Json) -> Vec<Problem> {
    let mut out = Vec::new();
    let lists: [(&'static str, &str, bool); 6] = [
        ("judgments", "Score regions", true),
        ("chainHeadJudgments", "Chain head regions", true),
        ("beforeCutAngleJudgments", "Before-cut regions", false),
        ("accuracyJudgments", "Center regions", false),
        ("afterCutAngleJudgments", "After-cut regions", false),
        ("timeDependenceJudgments", "Time dependency regions", false),
    ];
    for (key, name, required) in lists {
        let Some(list) = json.get(key).and_then(Json::as_array) else {
            if required {
                out.push(Problem { list: key, message: format!("{name}: there are none; a config needs at least one."), label: "Add one", fix: Fix::AddOne(key, false) });
            }
            continue;
        };
        if required && list.is_empty() {
            out.push(Problem { list: key, message: format!("{name}: there are none; a config needs at least one."), label: "Add one", fix: Fix::AddOne(key, true) });
            continue;
        }
        let ts: Vec<f64> = list.iter().map(|x| {
            let n = threshold(x);
            if n.is_nan() || n == 0.0 { 0.0 } else { n }
        }).collect();
        let sorted = ts.windows(2).all(|w| w[0] > w[1]);
        let dup = ts.iter().enumerate().find(|(i, t)| ts.iter().position(|u| u == *t) != Some(*i)).map(|(_, t)| *t);
        if let Some(d) = dup {
            out.push(Problem { list: key, message: format!("{name}: two regions start at {}. Each region needs its own starting value.", js_number(d)), label: "Merge them", fix: Fix::Merge(key) });
        } else if !sorted {
            out.push(Problem { list: key, message: format!("{name}: the regions are out of order (HSV wants the highest first)."), label: "Sort them", fix: Fix::Sort(key) });
        }
        if required && list.first().filter(|x| x.truthy()).and_then(|x| x.get("fade")).is_some_and(Json::truthy) {
            out.push(Problem { list: key, message: format!("{name}: the top region fades, but nothing is above it to fade into."), label: "Stop its fade", fix: Fix::StopFade(key) });
        }
    }
    if let Some(p) = json.get("timeDependenceDecimalPrecision") {
        let n = to_number(Some(p));
        if n < 0.0 || n > 99.0 {
            out.push(Problem { list: "timing", message: "Time dependency decimals must be 0 to 99.".into(), label: "Use 1", fix: Fix::Precision });
        }
    }
    if let Some(o) = json.get("timeDependenceDecimalOffset") {
        let n = to_number(Some(o));
        if n < 0.0 || n > 38.0 {
            out.push(Problem { list: "timing", message: "The time dependency scale must be 10^0 to 10^38.".into(), label: "Use ×100", fix: Fix::Offset });
        }
    }
    out
}

pub fn apply_fix(json: &mut Json, fix: &Fix) {
    match fix {
        Fix::AddOne(key, false) => set(json, key, Json::Arr(vec![white_region()])),
        Fix::AddOne(key, true) => {
            if let Some(a) = list_mut(json, key) {
                a.push(white_region());
            }
        }
        Fix::Merge(key) => {
            if let Some(a) = list_mut(json, key) {
                let all = a.clone();
                let mut k = 0;
                a.retain(|x| {
                    let first = all.iter().position(|y| strict_eq(y.get("threshold"), x.get("threshold"))) == Some(k);
                    k += 1;
                    first
                });
            }
        }
        Fix::Sort(key) => {
            if let Some(a) = list_mut(json, key) {
                // The page's comparator: NaN compares equal.
                a.sort_by(|x, y| (threshold(y) - threshold(x)).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal));
            }
        }
        Fix::StopFade(key) => {
            if let Some(x) = list_mut(json, key).and_then(|a| a.first_mut()) {
                set(x, "fade", Json::Bool(false));
            }
        }
        Fix::Precision => set(json, "timeDependenceDecimalPrecision", Json::Num(1.0)),
        Fix::Offset => set(json, "timeDependenceDecimalOffset", Json::Num(2.0)),
    }
}

/// JS `===`: objects / arrays compare by identity, so never equal here.
fn strict_eq(a: Option<&Json>, b: Option<&Json>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(Json::Num(x)), Some(Json::Num(y))) => x == y,
        (Some(Json::Str(x)), Some(Json::Str(y))) => x == y,
        (Some(Json::Bool(x)), Some(Json::Bool(y))) => x == y,
        (Some(Json::Null), Some(Json::Null)) => true,
        _ => false,
    }
}

const KEYS: [&str; 25] = [
    "majorVersion", "minorVersion", "patchVersion", "displayMode", "useFixedPos", "fixedPosX", "fixedPosY", "fixedPosZ", "fixedPosition", "targetPositionOffset", "doIntermediateUpdates", "assumeMaxPostSwing", "judgments", "chainHeadJudgments", "chainLinkDisplay", "beforeCutAngleJudgments", "accuracyJudgments", "afterCutAngleJudgments", "timeDependenceDecimalPrecision", "timeDependenceDecimalOffset", "timeDependenceJudgments", "randomizeBadCutDisplays", "badCutDisplays", "randomizeMissDisplays", "missDisplays",
];
const ITEM_KEYS: [&str; 8] = ["threshold", "text", "color", "fade", "type", "x", "y", "z"];

fn rename_keys(obj: &mut Json, names: &[&str]) -> usize {
    let Json::Obj(o) = obj else { return 0 };
    let mut n = 0;
    for name in names {
        if o.iter().any(|(k, _)| k == name) {
            continue;
        }
        let lower = name.to_lowercase();
        let Some(k) = o.iter().find(|(k, _)| k.to_lowercase() == lower).map(|(k, _)| k.clone()) else { continue };
        let v = obj_remove(o, &k).unwrap_or(Json::Null);
        // The page's obj[name] = obj[k] adds the name last.
        obj_set(o, name, v);
        n += 1;
    }
    n
}

/// Renames keys HSV reads case-insensitively to their camelCase; returns how many.
pub fn canonical_keys(json: &mut Json) -> usize {
    let mut n = rename_keys(json, &KEYS);
    let Json::Obj(o) = json else { return n };
    for (k, v) in o.iter_mut() {
        if matches!(k.as_str(), "judgments" | "chainHeadJudgments" | "beforeCutAngleJudgments" | "accuracyJudgments" | "afterCutAngleJudgments" | "timeDependenceJudgments" | "badCutDisplays" | "missDisplays") {
            if let Json::Arr(a) = v {
                for it in a {
                    n += rename_keys(it, &ITEM_KEYS);
                }
            }
        } else if matches!(k.as_str(), "chainLinkDisplay" | "fixedPosition" | "targetPositionOffset") {
            n += rename_keys(v, &ITEM_KEYS);
        }
    }
    n
}

/// What a new config starts from.
#[derive(Clone, Debug)]
pub struct StartPoint {
    pub id: &'static str,
    pub name: String,
    pub note: &'static str,
    pub json: Json,
}

fn norm(j: Json) -> Json {
    hsv::load_config(&j).config.map_or(j, |c| hsv::write_config(&c))
}

/// `current`: the selected entry's (name, HSV JSON) when it is a HitScoreVisualizer one.
pub fn start_points(current: Option<(&str, &Json)>) -> Vec<StartPoint> {
    let blank = Json::Obj(vec![
        ("majorVersion".into(), Json::Num(3.0)),
        ("minorVersion".into(), Json::Num(7.0)),
        ("patchVersion".into(), Json::Num(4.0)),
        ("displayMode".into(), Json::str("Format")),
        ("judgments".into(), Json::Arr(vec![white_region()])),
        ("chainHeadJudgments".into(), Json::Arr(vec![white_region()])),
    ]);
    let blank = hsv::load_config(&blank).config.map_or(Json::Null, |c| hsv::write_config(&c));
    let mut out = vec![
        StartPoint { id: "hsv-default", name: "HitScoreVisualizer's default".into(), note: "Colored score regions, + / − marks for the swing parts", json: norm(builtin_json("hsv-default").unwrap_or(Json::Null)) },
        StartPoint { id: "hsv-vanilla", name: "Like the game".into(), note: "HitScoreVisualizer's imitation of the game's grey scores", json: norm(builtin_json("hsv-vanilla").unwrap_or(Json::Null)) },
        StartPoint { id: "master", name: "Classic".into(), note: "The score in the classic viewer’s judgment colors", json: norm(builtin_json("master").unwrap_or(Json::Null)) },
        StartPoint { id: "blank", name: "Blank".into(), note: "One white region showing the score", json: blank },
    ];
    if let Some((name, json)) = current {
        out.insert(0, StartPoint { id: "current", name: format!("A copy of “{name}”"), note: "The config selected now", json: json.clone() });
    }
    out
}

/// Notes that are not errors: the values no region covers.
pub fn coverage(list: Option<&Json>, min: f64, required: bool) -> Option<String> {
    let list = list.and_then(Json::as_array).filter(|l| !l.is_empty())?;
    let low = list[list.len() - 1].get("threshold");
    if to_number(low) <= min {
        return None;
    }
    let text = low.map_or_else(|| "undefined".to_owned(), Json::to_js_string);
    Some(if required { format!("Scores below {text} have no region: they show the plain number in white.") } else { format!("Below {text} no region applies: the part shows nothing.") })
}

/// A score list the bars edit.
#[derive(Clone, Copy, Debug)]
pub struct ListSpec {
    pub key: &'static str,
    pub title: &'static str,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub colored: bool,
    /// The value the histogram reads: 'total' | 'before' | 'center' | 'after' | 'td'.
    pub value: &'static str,
    pub cuts: &'static [&'static str],
    pub gameplay: Option<&'static str>,
    pub token: Option<&'static str>,
    pub td: bool,
    pub hint: &'static str,
}

pub const LISTS: [ListSpec; 6] = [
    ListSpec { key: "judgments", title: "Score regions", min: 0.0, max: 115.0, step: 1.0, colored: true, value: "total", cuts: &["normal"], gameplay: None, token: None, td: false, hint: "The cut score of notes (0-115)" },
    ListSpec { key: "chainHeadJudgments", title: "Chain head regions", min: 0.0, max: 85.0, step: 1.0, colored: true, value: "total", cuts: &["chainHead"], gameplay: Some("chainHead"), token: None, td: false, hint: "The cut score of chain heads (0-85: no after-cut part)" },
    ListSpec { key: "beforeCutAngleJudgments", title: "Before-cut regions", min: 0.0, max: 70.0, step: 1.0, colored: false, value: "before", cuts: &["normal", "chainHead"], gameplay: None, token: Some("B"), td: false, hint: "What the “before-cut judgment” part shows, by the before-cut points (0-70)" },
    ListSpec { key: "accuracyJudgments", title: "Center regions", min: 0.0, max: 15.0, step: 1.0, colored: false, value: "center", cuts: &["normal", "chainHead"], gameplay: None, token: Some("C"), td: false, hint: "What the “center judgment” part shows, by the center points (0-15)" },
    ListSpec { key: "afterCutAngleJudgments", title: "After-cut regions", min: 0.0, max: 30.0, step: 1.0, colored: false, value: "after", cuts: &["normal"], gameplay: None, token: Some("A"), td: false, hint: "What the “after-cut judgment” part shows, by the after-cut points (0-30)" },
    ListSpec { key: "timeDependenceJudgments", title: "Time dependency regions", min: 0.0, max: 1.0, step: 0.01, colored: false, value: "td", cuts: &["normal", "chainHead"], gameplay: None, token: Some("T"), td: true, hint: "What the “time dependency judgment” part shows: 0 = the cut’s timing did not matter, 1 = it mattered most" },
];

pub fn list_spec(key: &str) -> &'static ListSpec {
    LISTS.iter().find(|l| l.key == key).unwrap_or(&LISTS[0])
}

/// (HSV's name, a plain name, what it shows).
pub const MODES: [(&str, &str, &str); 6] = [
    ("Format", "Your format", "Your text with its parts (score, points, judgments) filled in"),
    ("None", "Text, then score", "Your text as written, the score under it"),
    ("ScoreOnTop", "Score, then text", "The score, your text as written under it"),
    ("TextOnly", "Text only", "Your text as written, no score"),
    ("Numeric", "Score only", "Only the score, in the region’s color"),
    ("Directions", "Text and arrow", "Your text and an arrow toward the note’s center"),
];

pub fn fmt(v: f64, l: &ListSpec) -> String {
    if l.step >= 1.0 { js_number(js_round(v)) } else { js_to_fixed(v, 2) }
}

/// The region's colour, faded toward the one above.
pub fn color_at(list: &[Json], v: f64) -> Vec<f64> {
    let i = region_at(list, v);
    if i < 0 {
        return vec![1.0, 1.0, 1.0];
    }
    let i = i as usize;
    let c = hsv::read_color(list[i].get("color"));
    if !list[i].get("fade").is_some_and(Json::truthy) || i == 0 {
        return c.to_vec();
    }
    let up = &list[i - 1];
    let c2 = hsv::read_color(up.get("color"));
    let t = if !strict_eq(up.get("threshold"), list[i].get("threshold")) {
        let x = (v - threshold(&list[i])) / (threshold(up) - threshold(&list[i]));
        if x.is_nan() { f64::NAN } else { x.clamp(0.0, 1.0) }
    } else {
        0.0
    };
    (0..4).map(|k| c[k] + (c2[k] - c[k]) * t).collect()
}

/// A bar's range: whole, or zoomed in where the replay's cuts are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub cells: f64,
    pub zoomed: bool,
    pub zoomable: bool,
}

pub fn view_of(l: &ListSpec, list: &[Json], values: Option<&[f64]>, zoom: bool) -> View {
    let view = |min: f64, zoomable: bool| View { min, max: l.max, step: l.step, cells: js_round((l.max - min) / l.step) + 1.0, zoomed: min > l.min, zoomable };
    let z = match values.filter(|v| v.len() >= 10) {
        Some(v) => {
            let mut s = v.to_vec();
            s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            s[(s.len() as f64 * 0.03).floor() as usize]
        }
        None => {
            let ts: Vec<f64> = list[..list.len().saturating_sub(1)].iter().map(threshold).filter(|t| *t > l.min && *t <= l.max).collect();
            if ts.is_empty() { l.min } else { ts.iter().copied().fold(f64::INFINITY, js_min) }
        }
    };
    let span = l.max - l.min;
    let mut vmin = js_min(z - span * 0.03, l.max - span * 0.2);
    vmin = if l.step >= 1.0 { vmin.floor() } else { (vmin / l.step).floor() * l.step };
    vmin = js_max(l.min, vmin);
    if l.step < 1.0 {
        vmin = fixed_num(vmin, 6);
    }
    if vmin <= l.min {
        return view(l.min, false);
    }
    view(if zoom { vmin } else { l.min }, true)
}

pub fn cell_value(v: &View, k: f64) -> f64 {
    if v.step >= 1.0 { v.min + k } else { fixed_num(v.min + k * v.step, 6) }
}

/// The region editor's (split point, whether it can split, the upper end's text).
pub fn region_numbers(l: &ListSpec, list: &[Json], i: usize) -> (f64, bool, String) {
    let Some(r) = regions(list, l.max).into_iter().find(|x| x.index == i) else { return (f64::NAN, false, String::new()) };
    let top = if l.step >= 1.0 { js_min(r.to, l.max + 1.0) } else { js_min(r.to, l.max) };
    let mid = if l.step >= 1.0 { ((r.from + top) / 2.0).floor() } else { fixed_num(js_round((r.from + top) / 2.0 / l.step) * l.step, 6) };
    let can = mid > r.from && mid < r.to;
    let upper = if i > 0 {
        if l.step >= 1.0 { format!("to {}", fmt(threshold(&list[i - 1]) - 1.0, l)) } else { format!("to below {}", fmt(threshold(&list[i - 1]), l)) }
    } else {
        "and up".into()
    };
    (mid, can, upper)
}

pub fn new_region(l: &ListSpec) -> Json {
    if l.colored {
        Json::Obj(vec![("threshold".into(), Json::Num(l.min)), ("text".into(), Json::str("%s")), ("color".into(), white()), ("fade".into(), Json::Bool(false))])
    } else {
        Json::Obj(vec![("threshold".into(), Json::Num(l.min)), ("text".into(), Json::str(""))])
    }
}

/// A judgment's tokens are filled in only in Format mode.
pub fn ctx_for(json: &Json) -> Ctx {
    let mode = json.get("displayMode").filter(|v| v.truthy()).map_or_else(String::new, Json::to_js_string);
    if mode.to_lowercase() == "format" { Ctx::Format } else { Ctx::Plain }
}

fn nullish<'a>(json: &'a Json, key: &str) -> Option<&'a Json> {
    json.get(key).filter(|v| !matches!(v, Json::Null))
}

/// The time dependency as %t shows it, scaled and rounded as the config says.
pub fn td_number(json: &Json, td: f64) -> String {
    let off = nullish(json, "timeDependenceDecimalOffset").map_or(2.0, |v| to_number(Some(v)));
    let prec = nullish(json, "timeDependenceDecimalPrecision").map_or(1.0, |v| to_number(Some(v)));
    let p = js_max(0.0, js_min(20.0, prec));
    js_to_fixed(td * 10f64.powf(off), if p.is_nan() { 0 } else { p.trunc() as usize })
}

/// A time dependency text with a sample value.
pub fn td_preview(text: &str, json: &Json) -> String {
    let t = td_number(json, 0.123);
    parse(text, Ctx::Td)
        .into_iter()
        .map(|it| match it {
            Item::Tok(v) => match v.as_str() {
                "t" => t.clone(),
                "n" => "\n".into(),
                "%" => "%".into(),
                _ => format!("%{v}"),
            },
            Item::Text(v) | Item::Tag(v) => v,
        })
        .collect()
}

fn lead_alpha(items: &[Item]) -> bool {
    matches!(items.first(), Some(Item::Tag(v)) if tag_info(v).name == "alpha")
}

/// A leading <alpha=#xx> tag's value (0..255), else 255.
pub fn opacity_of(text: &str) -> f64 {
    let items = parse(text, Ctx::Format);
    if !lead_alpha(&items) {
        return 255.0;
    }
    let v = tag_info(items[0].value()).value.filter(|v| !v.is_empty()).unwrap_or_else(|| "#FF".into());
    let hex: String = v.chars().skip(1).take(2).collect();
    let n = js_parse_int(&hex, 16);
    if n.is_nan() || n == 0.0 { 0.0 } else { n }
}

/// Sets the leading alpha tag (255 removes it).
pub fn with_opacity(text: &str, v: u32) -> String {
    let mut items = parse(text, Ctx::Format);
    if v >= 255 {
        if lead_alpha(&items) {
            items.remove(0);
        }
    } else {
        let tag = Item::Tag(format!("<alpha=#{v:02X}>"));
        if lead_alpha(&items) {
            items[0] = tag;
        } else {
            items.insert(0, tag);
        }
    }
    serialize(&items, Ctx::Format)
}

/// A BeatLeader config id from an id, a ?hsvConfig= link or a /hsvconfig/<id> API URL.
pub fn config_id_of(text: &str) -> Option<String> {
    let t = text.trim();
    if !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit()) {
        return Some(t.to_owned());
    }
    let lower = t.to_lowercase();
    let digits = |from: usize| -> String { t[from..].chars().take_while(char::is_ascii_digit).collect() };
    // /[?&]hsvConfig=(\d+)/i
    let mut at = 0;
    while let Some(p) = lower[at..].find("hsvconfig=") {
        let s = at + p;
        if s > 0 && matches!(lower.as_bytes()[s - 1], b'?' | b'&') {
            let d = digits(s + "hsvconfig=".len());
            if !d.is_empty() {
                return Some(d);
            }
        }
        at = s + 1;
    }
    // /\/hsvconfig\/(\d+)(?:[/?#]|$)/i
    at = 0;
    while let Some(p) = lower[at..].find("/hsvconfig/") {
        let s = at + p + "/hsvconfig/".len();
        let d = digits(s);
        if !d.is_empty() {
            let after = t[s + d.len()..].chars().next();
            if after.is_none_or(|c| matches!(c, '/' | '?' | '#')) {
                return Some(d);
            }
        }
        at = at + p + 1;
    }
    None
}

/// An HSV colour as a colour input's '#rrggbb'.
pub fn to_hex(c: &[f64]) -> String {
    let mut s = String::from("#");
    for i in 0..3 {
        let v = c.get(i).copied().filter(|v| !v.is_nan() && *v != 0.0).unwrap_or(0.0).clamp(0.0, 1.0);
        s.push_str(&format!("{:02x}", js_round(v * 255.0) as u32));
    }
    s
}

/// '#rrggbb' as HSV's rgb, three decimals.
pub fn from_hex(h: &str) -> [f64; 3] {
    // String.prototype.slice clamps to the text's end.
    let c: Vec<char> = h.chars().collect();
    [1, 3, 5].map(|i| {
        let part: String = c[i.min(c.len())..(i + 2).min(c.len())].iter().collect();
        js_round(js_parse_int(&part, 16) / 255.0 * 1000.0) / 1000.0
    })
}

/// The built-in looks: (id, name, kind, note).
pub const BUILTINS: [(&str, &str, &str, &str); 4] = [
    ("game", "The game's", "game", "Beat Saber's own flying scores, MISS and X"),
    ("master", "Classic", "master", "The classic replay viewer: the final score in its judgment color"),
    ("hsv-default", "HitScoreVisualizer default", "hsv", "HitScoreVisualizer 3.7.4's default config"),
    ("hsv-vanilla", "HitScoreVisualizer vanilla", "hsv", "HitScoreVisualizer's imitation of the game"),
];

/// A built-in's HSV JSON as the page's models write it (None: the game's look). The Classic model has no time
/// dependency or randomize fields, and the models set `fade` only where it is true.
pub fn builtin_json(id: &str) -> Option<Json> {
    let (mut j, master) = match id {
        "master" => (hsv::write_config(&hsv::master_config()), true),
        "hsv-default" => (hsv::write_config(&hsv::hsv_default_config()), false),
        "hsv-vanilla" => (hsv::write_config(&hsv::hsv_vanilla_config()), false),
        _ => return None,
    };
    if let Json::Obj(o) = &mut j {
        if master {
            for k in ["timeDependenceDecimalPrecision", "timeDependenceDecimalOffset", "randomizeBadCutDisplays", "randomizeMissDisplays"] {
                obj_remove(o, k);
            }
        }
        for (k, v) in o.iter_mut() {
            if let (true, Json::Arr(a)) = (k == "judgments" || k == "chainHeadJudgments", v) {
                for it in a {
                    if let Json::Obj(io) = it {
                        if io.iter().any(|(k, v)| k == "fade" && *v == Json::Bool(false)) {
                            obj_remove(io, "fade");
                        }
                    }
                }
            }
        }
    }
    Some(j)
}

pub fn export_name(name: &str) -> String {
    let n: String = name.chars().map(|c| if r#"\/:*?"<>|"#.contains(c) { '_' } else { c }).collect();
    if n.is_empty() { "HitScoreVisualizerConfig.json".into() } else { format!("{n}.json") }
}

/// The file name without a .json / .hsv / .hsvconfig extension.
pub fn import_name(file: &str) -> String {
    let lower = file.to_lowercase();
    for ext in [".json", ".hsv", ".hsvconfig"] {
        if lower.ends_with(ext) {
            return file[..file.len() - ext.len()].to_owned();
        }
    }
    file.to_owned()
}

/// Ok((the HSV JSON to keep, the message, whether it warns)) or Err(the message).
pub fn import_text(text: &str, name: &str) -> Result<(Json, String, bool), String> {
    let r = hsv::load_config(&Json::str(text));
    let Some(config) = r.config.as_ref() else {
        return Err(format!("Not imported: {} {}", hsv::state_description(r.state, None), r.error.clone().unwrap_or_default()));
    };
    if matches!(r.state, hsv::ConfigState::NewerVersion | hsv::ConfigState::Incompatible) {
        return Err(format!("Not imported: {}", hsv::state_description(r.state, Some(config))));
    }
    let shown = if name.is_empty() { "Imported config" } else { name };
    let mut notes = Vec::new();
    if r.migrated {
        notes.push(format!("migrated from HSV {}", r.from.clone().unwrap_or_else(|| "null".into())));
    }
    if !r.warnings.is_empty() {
        notes.push(format!("validation failed: {} (fix it in the editor)", r.warnings.join("; ")));
    }
    let message = format!("Imported \"{shown}\"{}.", if notes.is_empty() { String::new() } else { format!(": {}", notes.join(", ")) });
    Ok((hsv::write_config(config), message, !r.warnings.is_empty()))
}

/// A row of the field-by-field form (hit-scores-ui.js renderAdvanced).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdvKind {
    /// threshold, text, colour, fade.
    Judgment,
    /// threshold (`float`: fractional), text.
    Segment { float: bool },
    /// text, colour (`bad`: and a bad cut type).
    Display { bad: bool },
}

/// The form's lists in order: (key, label, kind, nullable). The chain link display comes after the chain head
/// judgments, the "Random bad cut texts" / "Random miss texts" switches before their lists.
pub const ADV_LISTS: [(&str, &str, AdvKind, bool); 8] = [
    ("judgments", "Judgments (highest threshold first)", AdvKind::Judgment, false),
    ("chainHeadJudgments", "Chain head judgments", AdvKind::Judgment, false),
    ("beforeCutAngleJudgments", "Before cut (%B, 0-70)", AdvKind::Segment { float: false }, true),
    ("accuracyJudgments", "Accuracy (%C, 0-15)", AdvKind::Segment { float: false }, true),
    ("afterCutAngleJudgments", "After cut (%A, 0-30)", AdvKind::Segment { float: false }, true),
    ("timeDependenceJudgments", "Time dependence (%T, 0-1)", AdvKind::Segment { float: true }, true),
    ("badCutDisplays", "Bad cut displays", AdvKind::Display { bad: true }, true),
    ("missDisplays", "Miss displays", AdvKind::Display { bad: false }, true),
];

/// The Display mode select's options.
pub const DISPLAY_MODES: [&str; 6] = ["None", "Format", "TextOnly", "Numeric", "ScoreOnTop", "Directions"];

fn white() -> Json {
    Json::Arr(vec![Json::Num(1.0); 4])
}

pub fn adv_new_item(kind: AdvKind) -> Json {
    let o = |v: Vec<(&str, Json)>| Json::Obj(v.into_iter().map(|(k, v)| (k.to_owned(), v)).collect());
    match kind {
        AdvKind::Judgment => o(vec![("threshold", Json::Num(0.0)), ("text", Json::str("%s")), ("color", white()), ("fade", Json::Bool(false))]),
        AdvKind::Segment { .. } => o(vec![("threshold", Json::Num(0.0)), ("text", Json::str(""))]),
        AdvKind::Display { bad: true } => o(vec![("text", Json::str("Bad cut")), ("color", white()), ("type", Json::str("All"))]),
        AdvKind::Display { bad: false } => o(vec![("text", Json::str("MISS")), ("color", white())]),
    }
}

/// The chain link display switched on.
pub fn adv_chain_link_new() -> Json {
    Json::Obj(vec![("text".into(), Json::str("%s")), ("color".into(), white())])
}

/// An empty field is the default, else Number(text); an integer field truncated (NaN stays NaN).
pub fn adv_number(text: &str, int: bool, def: f64) -> f64 {
    let v = if text.trim().is_empty() { def } else { to_number(Some(&Json::str(text))) };
    if int { v.trunc() } else { v }
}

/// JS Number(text) || 0.
pub fn adv_number_or_zero(text: &str) -> f64 {
    let v = to_number(Some(&Json::str(text)));
    if v.is_nan() || v == 0.0 { 0.0 } else { v }
}

/// The select's option for String(displayMode || 'None'), compared without case.
pub fn adv_display_mode(json: &Json) -> Option<usize> {
    let m = json.get("displayMode").filter(|v| v.truthy()).map_or_else(|| "None".to_owned(), Json::to_js_string).to_lowercase();
    DISPLAY_MODES.iter().position(|d| d.to_lowercase() == m)
}

/// fixedPosition / targetPositionOffset as an array or an object; a missing coordinate is 0.
pub fn adv_vector(json: &Json, key: &str) -> Option<[f64; 3]> {
    match json.get(key)? {
        Json::Arr(a) => Some([0, 1, 2].map(|i| a.get(i).map_or(0.0, |v| to_number(Some(v))))),
        o @ Json::Obj(_) => Some(["x", "y", "z"].map(|k| o.get(k).map_or(0.0, |v| to_number(Some(v))))),
        _ => None,
    }
}

/// On: {x: 0, y: 0, z: 0}; off: left out.
pub fn adv_vector_toggle(json: &mut Json, key: &str, on: bool) {
    if let Json::Obj(o) = json {
        if on {
            obj_set(o, key, Json::Obj(["x", "y", "z"].iter().map(|k| ((*k).to_owned(), Json::Num(0.0))).collect()));
        } else {
            obj_remove(o, key);
        }
    }
}

/// The array form becomes the object form first, as the page converts it.
pub fn adv_vector_set(json: &mut Json, key: &str, i: usize, v: f64) {
    let Some([x, y, z]) = adv_vector(json, key) else { return };
    let Json::Obj(o) = json else { return };
    if matches!(json_get(o, key), Some(Json::Arr(_))) {
        obj_set(o, key, Json::Obj(vec![("x".into(), Json::Num(x)), ("y".into(), Json::Num(y)), ("z".into(), Json::Num(z))]));
    }
    if let Some(Json::Obj(v3)) = o.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v) {
        obj_set(v3, ["x", "y", "z"][i.min(2)], Json::Num(v));
    }
}

fn json_get<'a>(o: &'a [(String, Json)], key: &str) -> Option<&'a Json> {
    o.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// The 4th value is kept (1 when there is none).
pub fn adv_color_rgb(item: &mut Json, hex: &str) {
    let fourth = item.get("color").and_then(Json::as_array).and_then(|a| a.get(3)).filter(|v| !matches!(v, Json::Null)).cloned().unwrap_or(Json::Num(1.0));
    let [r, g, b] = from_hex(hex);
    if let Json::Obj(o) = item {
        obj_set(o, "color", Json::Arr(vec![Json::Num(r), Json::Num(g), Json::Num(b), fourth]));
    }
}

/// The colour's 4th value; a missing colour is white first.
pub fn adv_color_alpha(item: &mut Json, text: &str) {
    let Json::Obj(o) = item else { return };
    let mut c = match json_get(o, "color") {
        Some(Json::Arr(a)) => a.clone(),
        _ => vec![Json::Num(1.0); 4],
    };
    while c.len() < 4 {
        c.push(Json::Num(1.0));
    }
    c[3] = Json::Num(adv_number_or_zero(text));
    obj_set(o, "color", Json::Arr(c));
}

/// Moves row `i` above the one before it.
pub fn adv_list_up(json: &mut Json, key: &str, i: usize) {
    if let Some(a) = list_mut(json, key) {
        if i > 0 && i < a.len() {
            let item = a.remove(i);
            a.insert(i - 1, item);
        }
    }
}

pub fn adv_list_remove(json: &mut Json, key: &str, i: usize) {
    if let Some(a) = list_mut(json, key) {
        if i < a.len() {
            a.remove(i);
        }
    }
}

pub fn adv_list_add(json: &mut Json, key: &str, kind: AdvKind) {
    if let Some(a) = list_mut(json, key) {
        a.push(adv_new_item(kind));
    }
}

/// "In the config": `[]` on, left out off.
pub fn adv_list_enable(json: &mut Json, key: &str, on: bool) {
    if let Json::Obj(o) = json {
        if on {
            obj_set(o, key, Json::Arr(Vec::new()));
        } else {
            obj_remove(o, key);
        }
    }
}

#[cfg(test)]
mod advanced_tests {
    use super::*;
    use bsr_shell_core::json::parse;

    #[test]
    fn advanced_form_rules() {
        assert_eq!(adv_number("", false, 2.0), 2.0);
        assert_eq!(adv_number(" 7.9 ", true, 0.0), 7.0);
        assert_eq!(adv_number("-7.9", true, 0.0), -7.0);
        assert_eq!(adv_number("1e2", true, 0.0), 100.0);
        assert!(adv_number("abc", true, 0.0).is_nan());
        assert_eq!(adv_number_or_zero("abc"), 0.0);
        assert_eq!(adv_number_or_zero("0.25"), 0.25);
        assert_eq!(adv_display_mode(&parse(r#"{"displayMode":"format"}"#).unwrap()), Some(1));
        assert_eq!(adv_display_mode(&parse(r#"{}"#).unwrap()), Some(0));
        assert_eq!(adv_display_mode(&parse(r#"{"displayMode":"odd"}"#).unwrap()), None);
        let mut j = parse(r#"{"fixedPosition":[1,2,3]}"#).unwrap();
        assert_eq!(adv_vector(&j, "fixedPosition"), Some([1.0, 2.0, 3.0]));
        adv_vector_set(&mut j, "fixedPosition", 1, 5.0);
        assert_eq!(j.stringify(), r#"{"fixedPosition":{"x":1,"y":5,"z":3}}"#);
        adv_vector_toggle(&mut j, "fixedPosition", false);
        adv_vector_toggle(&mut j, "targetPositionOffset", true);
        assert_eq!(j.stringify(), r#"{"targetPositionOffset":{"x":0,"y":0,"z":0}}"#);
        let mut item = parse(r#"{"text":"x","color":[0,0,0,0.5]}"#).unwrap();
        adv_color_rgb(&mut item, "#ff8000");
        assert_eq!(item.stringify(), r#"{"text":"x","color":[1,0.502,0,0.5]}"#);
        adv_color_alpha(&mut item, "");
        assert_eq!(item.stringify(), r#"{"text":"x","color":[1,0.502,0,0]}"#);
        let mut bare = parse(r#"{"text":"y"}"#).unwrap();
        adv_color_rgb(&mut bare, "#000000");
        assert_eq!(bare.stringify(), r#"{"text":"y","color":[0,0,0,1]}"#);
        let mut c = parse(r#"{"judgments":[{"threshold":115,"text":"a"},{"threshold":100,"text":"b"}]}"#).unwrap();
        adv_list_up(&mut c, "judgments", 1);
        adv_list_add(&mut c, "judgments", AdvKind::Judgment);
        adv_list_remove(&mut c, "judgments", 0);
        assert_eq!(c.stringify(), r#"{"judgments":[{"threshold":115,"text":"a"},{"threshold":0,"text":"%s","color":[1,1,1,1],"fade":false}]}"#);
        adv_list_enable(&mut c, "missDisplays", true);
        adv_list_add(&mut c, "missDisplays", AdvKind::Display { bad: false });
        adv_list_enable(&mut c, "badCutDisplays", true);
        adv_list_add(&mut c, "badCutDisplays", AdvKind::Display { bad: true });
        assert!(c.stringify().ends_with(r#""missDisplays":[{"text":"MISS","color":[1,1,1,1]}],"badCutDisplays":[{"text":"Bad cut","color":[1,1,1,1],"type":"All"}]}"#), "{}", c.stringify());
        adv_list_enable(&mut c, "missDisplays", false);
        assert!(!c.stringify().contains("missDisplays"));
        assert_eq!(adv_chain_link_new().stringify(), r#"{"text":"%s","color":[1,1,1,1]}"#);
        assert_eq!(adv_new_item(AdvKind::Segment { float: true }).stringify(), r#"{"threshold":0,"text":""}"#);
    }
}
