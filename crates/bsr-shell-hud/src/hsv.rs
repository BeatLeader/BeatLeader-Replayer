//! HitScoreVisualizer configs: a port of web/hsv-config.js (itself ported from HitScoreVisualizer 3.7.4,
//! github.com/ErisApps/HitScoreVisualizer, MIT License, Copyright (c) 2020 Eris): the model, loading (Newtonsoft.Json as
//! HSV configures it: case-insensitive names, enums by name or number, ColorArrayConverter's regex, nulls ignored),
//! validation, migration, the judgments and the format tokens, the bad-cut / miss display pick.

use bsr_shell_core::json::{self, js_number, Json};

pub const HSV_VERSION: [f64; 3] = [3.0, 7.0, 4.0];
const MIGRATIONS: [[f64; 3]; 6] = [[2.0, 0.0, 0.0], [2.0, 1.0, 0.0], [2.0, 2.0, 3.0], [3.0, 2.0, 0.0], [3.0, 4.0, 0.0], [3.0, 6.0, 0.0]];
pub const DISPLAY_MODES: [&str; 6] = ["none", "format", "textOnly", "numeric", "scoreOnTop", "directions"];
pub const BAD_CUT_TYPES: [&str; 4] = ["All", "WrongDirection", "WrongColor", "Bomb"];
const WHITE: [f64; 4] = [1.0; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfigState {
    Broken,
    Incompatible,
    ValidationFailed,
    NeedsMigration,
    Compatible,
    NewerVersion,
}

impl ConfigState {
    pub fn name(self) -> &'static str {
        match self {
            ConfigState::Broken => "Broken",
            ConfigState::Incompatible => "Incompatible",
            ConfigState::ValidationFailed => "ValidationFailed",
            ConfigState::NeedsMigration => "NeedsMigration",
            ConfigState::Compatible => "Compatible",
            ConfigState::NewerVersion => "NewerVersion",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Judgment {
    pub threshold: f64,
    pub text: Option<String>,
    pub color: [f64; 4],
    pub fade: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Segment {
    pub threshold: f64,
    pub text: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    pub text: Option<String>,
    pub color: [f64; 4],
    /// Bad-cut displays: BAD_CUT_TYPES' name.
    pub kind: Option<&'static str>,
}

/// HsvConfigModel. `None`: undefined / null in the JS model.
#[derive(Clone, Debug, PartialEq)]
pub struct Config {
    pub major: f64,
    pub minor: f64,
    pub patch: f64,
    pub display_mode: &'static str,
    pub use_fixed_pos: bool,
    pub fixed_pos: [f64; 3],
    pub fixed_position: Option<[f64; 3]>,
    pub target_position_offset: Option<[f64; 3]>,
    pub do_intermediate_updates: bool,
    pub assume_max_post_swing: bool,
    pub judgments: Option<Vec<Judgment>>,
    pub chain_head_judgments: Option<Vec<Judgment>>,
    pub chain_link_display: Option<Display>,
    pub before_cut_angle_judgments: Option<Vec<Segment>>,
    pub accuracy_judgments: Option<Vec<Segment>>,
    pub after_cut_angle_judgments: Option<Vec<Segment>>,
    pub td_precision: f64,
    pub td_offset: f64,
    pub td_judgments: Option<Vec<Segment>>,
    pub randomize_bad_cut_displays: bool,
    pub bad_cut_displays: Option<Vec<Display>>,
    pub randomize_miss_displays: bool,
    pub miss_displays: Option<Vec<Display>>,
}

fn j(threshold: f64, text: &str, color: [f64; 4], fade: bool) -> Judgment {
    Judgment { threshold, text: Some(text.to_owned()), color, fade }
}

fn seg(threshold: f64, text: &str) -> Segment {
    Segment { threshold, text: Some(text.to_owned()) }
}

fn blank() -> Config {
    Config {
        major: 3.0,
        minor: 7.0,
        patch: 4.0,
        display_mode: "format",
        use_fixed_pos: false,
        fixed_pos: [0.0; 3],
        fixed_position: None,
        target_position_offset: None,
        do_intermediate_updates: true,
        assume_max_post_swing: false,
        judgments: None,
        chain_head_judgments: None,
        chain_link_display: None,
        before_cut_angle_judgments: None,
        accuracy_judgments: None,
        after_cut_angle_judgments: None,
        td_precision: 1.0,
        td_offset: 2.0,
        td_judgments: None,
        randomize_bad_cut_displays: true,
        bad_cut_displays: None,
        randomize_miss_displays: true,
        miss_displays: None,
    }
}

/// HsvConfigModel.Default (3.7.4).
pub fn hsv_default_config() -> Config {
    let (w, b, g, y, r) = ([1.0, 1.0, 1.0, 1.0], [0.0, 0.5, 1.0, 1.0], [0.0, 1.0, 0.0, 1.0], [1.0, 1.0, 0.0, 1.0], [1.0, 0.0, 0.0, 1.0]);
    Config {
        judgments: Some(vec![
            j(115.0, "<size=150%><u>%s</u></size>", w, false),
            j(110.0, "%B<size=120%>%C%s</u></size>%A", b, false),
            j(105.0, "%B%C%s</u>%A", g, false),
            j(100.0, "%B%C%s</u>%A", y, false),
            j(50.0, "%B<size=80%>%s</size>%A", r, true),
            j(0.0, "%B<size=80%>%s</size>%A", r, false),
        ]),
        chain_head_judgments: Some(vec![
            j(85.0, "<size=150%><u>%s</u></size>", w, false),
            j(80.0, "%B<size=120%>%C%s</u></size>", b, false),
            j(75.0, "%B%C%s</u>", g, false),
            j(70.0, "%B%C%s</u>", y, false),
            j(35.0, "%B<size=80%>%s</size>", r, true),
            j(0.0, "%B<size=80%>%s</size>", r, false),
        ]),
        chain_link_display: Some(Display { text: Some("<alpha=#80><size=80%>%s".into()), color: w, kind: None }),
        before_cut_angle_judgments: Some(vec![seg(70.0, " + "), seg(0.0, "<color=#ff4f4f> - </color>")]),
        accuracy_judgments: Some(vec![seg(15.0, "<u>"), seg(0.0, "")]),
        after_cut_angle_judgments: Some(vec![seg(30.0, " + "), seg(0.0, "<color=#ff4f4f> - </color>")]),
        td_judgments: Some(Vec::new()),
        ..blank()
    }
}

/// HsvConfigModel.Vanilla (3.7.4).
pub fn hsv_vanilla_config() -> Config {
    let w = [1.0; 4];
    Config {
        judgments: Some(vec![j(104.0, "%C%s", w, false), j(0.0, "<alpha=#4C>%C%s", w, false)]),
        chain_head_judgments: Some(vec![j(77.0, "%C%s", w, false), j(0.0, "<alpha=#4C>%C%s", w, false)]),
        chain_link_display: Some(Display { text: Some("<u>%s".into()), color: w, kind: None }),
        accuracy_judgments: Some(vec![seg(15.0, "<u>")]),
        ..blank()
    }
}

/// The JS player's look: its judgments' colours.
pub fn master_config() -> Config {
    Config {
        display_mode: "numeric",
        do_intermediate_updates: false,
        judgments: Some(vec![
            j(115.0, "<size=200%>%s</size>", [1.0, 1.0, 1.0, 1.0], false),
            j(113.0, "<size=200%>%s</size>", [0.5215, 0.0, 1.0, 1.0], false),
            j(110.0, "<size=200%>%s</size>", [0.0, 0.6392, 1.0, 1.0], false),
            j(106.0, "<size=200%>%s</size>", [0.0, 1.0, 0.0, 1.0], false),
            j(100.0, "<size=200%>%s</size>", [1.0, 1.0, 0.0, 1.0], false),
            j(-1.0, "<size=200%>%s</size>", [1.0, 0.0, 0.22, 1.0], false),
        ]),
        chain_head_judgments: Some(vec![j(0.0, "%s", WHITE, false)]),
        randomize_bad_cut_displays: false,
        randomize_miss_displays: false,
        ..blank()
    }
}

/// Newtonsoft's reader takes // and /* */ comments and a trailing comma before ] or }; JSON.parse takes neither.
fn lenient_json(text: &str) -> String {
    let t: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut in_str = false;
    while i < t.len() {
        let c = t[i];
        if in_str {
            out.push(c);
            if c == '\\' {
                if let Some(&n) = t.get(i + 1) {
                    out.push(n);
                }
                i += 2;
                continue;
            }
            if c == '"' {
                in_str = false;
            }
            i += 1;
            continue;
        }
        if c == '"' {
            in_str = true;
            out.push(c);
            i += 1;
        } else if c == '/' && t.get(i + 1) == Some(&'/') {
            while i < t.len() && t[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && t.get(i + 1) == Some(&'*') {
            let rest: String = t[i + 2..].iter().collect();
            i = rest.find("*/").map_or(t.len(), |p| i + 2 + rest[..p].chars().count() + 2);
        } else if c == ',' && trailing_comma(&t[i + 1..(i + 200).min(t.len())]) {
            i += 1;
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// `/^\s*[\]}]/` on the next 200 characters with their comments removed.
fn trailing_comma(next: &[char]) -> bool {
    let s: String = next.iter().collect();
    let mut cleaned = String::new();
    let mut rest = s.as_str();
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix("//") {
            rest = r.find('\n').map_or("", |p| &r[p..]);
        } else if let Some(r) = rest.strip_prefix("/*") {
            match r.find("*/") {
                Some(p) => rest = &r[p + 2..],
                None => {
                    // No closing */: the regex doesn't match, the text stays.
                    cleaned.push_str("/*");
                    rest = r;
                }
            }
        } else {
            let c = rest.chars().next().unwrap();
            cleaned.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    cleaned.trim_start_matches(js_ws).starts_with([']', '}'])
}

fn js_ws(c: char) -> bool {
    c.is_whitespace() || c == '\u{feff}'
}

/// Newtonsoft's lookup: exact name first, then case-insensitive.
fn prop<'a>(o: &'a Json, name: &str) -> Option<&'a Json> {
    let obj = o.as_object()?;
    if let Some((_, v)) = obj.iter().find(|(k, _)| k == name) {
        return Some(v);
    }
    let lower = name.to_lowercase();
    obj.iter().find(|(k, _)| k.to_lowercase() == lower).map(|(_, v)| v)
}

fn some(v: Option<&Json>) -> Option<&Json> {
    v.filter(|v| !matches!(v, Json::Null))
}

type R<T> = Result<T, String>;

fn to_int(v: &Json, what: &str, unsigned: bool) -> R<f64> {
    let n = match v {
        Json::Bool(_) => return Err(format!("{what}: not a number")),
        Json::Str(s) => {
            let t = s.trim_matches(js_ws);
            let digits = t.strip_prefix(['+', '-']).unwrap_or(t);
            if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
                return Err(format!("{what}: \"{s}\" is not an integer"));
            }
            json::js_parse_int(s, 10)
        }
        Json::Num(n) => *n,
        _ => return Err(format!("{what}: not a number")),
    };
    if !n.is_finite() {
        return Err(format!("{what}: not a number"));
    }
    if n.fract() != 0.0 {
        return Err(format!("{what}: {} is not an integer", js_number(n)));
    }
    if unsigned && n < 0.0 {
        return Err(format!("{what}: {} is negative", js_number(n)));
    }
    Ok(n)
}

/// JS Number(string).
fn js_number_of(s: &str) -> f64 {
    let t = s.trim_matches(js_ws);
    if t.is_empty() {
        return 0.0;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let lower = t.to_ascii_lowercase();
    for (p, radix) in [("0x", 16), ("0o", 8), ("0b", 2)] {
        if let Some(d) = lower.strip_prefix(p) {
            return if !d.is_empty() && d.chars().all(|c| c.is_digit(radix)) { u128::from_str_radix(d, radix).map_or(f64::NAN, |v| v as f64) } else { f64::NAN };
        }
    }
    let ok = t.bytes().all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-')) && !t.contains("inf");
    if ok { t.parse::<f64>().unwrap_or(f64::NAN) } else { f64::NAN }
}

fn to_float(v: &Json, what: &str) -> R<f64> {
    let (n, blank) = match v {
        Json::Bool(_) => return Err(format!("{what}: not a number")),
        Json::Str(s) => (js_number_of(s), s.trim_matches(js_ws).is_empty()),
        Json::Num(n) => (*n, false),
        _ => return Err(format!("{what}: not a number")),
    };
    if !n.is_finite() || blank {
        return Err(format!("{what}: not a number"));
    }
    Ok(n)
}

fn to_bool(v: &Json, what: &str) -> R<bool> {
    match v {
        Json::Bool(b) => Ok(*b),
        Json::Str(s) if s.trim_matches(js_ws).eq_ignore_ascii_case("true") => Ok(true),
        Json::Str(s) if s.trim_matches(js_ws).eq_ignore_ascii_case("false") => Ok(false),
        Json::Num(n) if n.fract() == 0.0 && n.is_finite() => Ok(*n != 0.0),
        _ => Err(format!("{what}: not a boolean")),
    }
}

fn to_str(v: Option<&Json>, what: &str) -> R<Option<String>> {
    match v {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Arr(_)) | Some(Json::Obj(_)) => Err(format!("{what}: not a string")),
        Some(v) => Ok(Some(v.to_js_string())),
    }
}

fn to_enum(v: &Json, names: &[&'static str], what: &str) -> R<&'static str> {
    if let Json::Num(n) = v {
        if n.fract() == 0.0 && *n >= 0.0 && (*n as usize) < names.len() {
            return Ok(names[*n as usize]);
        }
    }
    if let Json::Str(s) = v {
        let t = s.trim_matches(js_ws);
        if let Some(hit) = names.iter().find(|n| n.to_lowercase() == t.to_lowercase()) {
            return Ok(hit);
        }
        if !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit()) {
            if let Ok(k) = t.parse::<usize>() {
                if k < names.len() {
                    return Ok(names[k]);
                }
            }
        }
    }
    Err(format!("{what}: \"{}\" is not one of {}", v.to_js_string(), names.join(", ")))
}

/// Newtonsoft's JValue.ToString: .NET's "R", scientific below 1e-5 and from 1e15 on.
fn net_number_text(n: f64) -> String {
    if !n.is_finite() {
        return "NaN".into();
    }
    let a = n.abs();
    if a != 0.0 && !(1e-5..1e15).contains(&a) {
        // Shortest digits; the colour regex rejects these anyway.
        let s = format!("{n:e}");
        let (m, e) = s.split_once('e').unwrap_or((&s, "0"));
        let e: i32 = e.parse().unwrap_or(0);
        return format!("{m}E{}{}", if e < 0 { "-" } else { "+" }, e.abs());
    }
    js_number(n)
}

/// COLOR_REGEX's search: `[` r `,` g `,` b `,` a `]`, each `\d+(\.?\d+)?`, whitespace around.
fn color_regex(text: &str) -> Option<[f64; 4]> {
    let b = text.as_bytes();
    let ws = |i: &mut usize| {
        while *i < b.len() && matches!(b[*i], b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c) {
            *i += 1;
        }
    };
    let number = |i: &mut usize| -> Option<f64> {
        let start = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        if *i == start {
            return None;
        }
        // (\.?\d+)?: digits alone were already taken greedily.
        if *i + 1 < b.len() && b[*i] == b'.' && b[*i + 1].is_ascii_digit() {
            *i += 1;
            while *i < b.len() && b[*i].is_ascii_digit() {
                *i += 1;
            }
        }
        text[start..*i].parse().ok()
    };
    for s in 0..b.len() {
        if b[s] != b'[' {
            continue;
        }
        let mut i = s + 1;
        let mut c = [0.0; 4];
        let mut ok = true;
        for (k, slot) in c.iter_mut().enumerate() {
            ws(&mut i);
            match number(&mut i) {
                Some(v) => *slot = v,
                None => {
                    ok = false;
                    break;
                }
            }
            ws(&mut i);
            let want = if k < 3 { b',' } else { b']' };
            if i < b.len() && b[i] == want {
                i += 1;
            } else {
                ok = false;
                break;
            }
        }
        if ok {
            return Some(c);
        }
    }
    None
}

/// ColorArrayConverter.ReadJson: the regex over the token's text; else (0, 0, 0, 0).
pub fn read_color(v: Option<&Json>) -> [f64; 4] {
    let text = match v {
        None | Some(Json::Null) => return [0.0; 4],
        Some(Json::Arr(a)) => format!("[{}]", a.iter().map(|x| if let Json::Num(n) = x { net_number_text(*n) } else { x.stringify() }).collect::<Vec<_>>().join(", ")),
        Some(o @ Json::Obj(_)) => o.stringify(),
        Some(x) => x.to_js_string(),
    };
    color_regex(&text).unwrap_or([0.0; 4])
}

fn read_vector(v: &Json, what: &str) -> R<Option<[f64; 3]>> {
    if v.as_object().is_none() {
        return Err(format!("{what}: not an object {{x, y, z}}"));
    }
    let mut out = [0.0; 3];
    for (i, k) in ["x", "y", "z"].iter().enumerate() {
        if let Some(c) = some(prop(v, k)) {
            out[i] = to_float(c, &format!("{what}.{k}"))?;
        }
    }
    Ok(Some(out))
}

fn read_list<T>(v: &Json, what: &str, item: impl Fn(&Json, &str) -> R<Option<T>>) -> R<Option<Vec<Option<T>>>> {
    let Some(a) = v.as_array() else { return Err(format!("{what}: not a list")) };
    a.iter().enumerate().map(|(i, x)| item(x, &format!("{what}[{i}]"))).collect::<R<Vec<_>>>().map(Some)
}

fn read_object<'a>(v: &'a Json, what: &str) -> R<Option<&'a Json>> {
    match v {
        Json::Null => Ok(None),
        Json::Obj(_) => Ok(Some(v)),
        _ => Err(format!("{what}: not an object")),
    }
}

fn read_judgment(v: &Json, what: &str) -> R<Option<Judgment>> {
    let Some(o) = read_object(v, what)? else { return Ok(None) };
    Ok(Some(Judgment {
        threshold: some(prop(o, "threshold")).map_or(Ok(0.0), |t| to_int(t, &format!("{what}.threshold"), false))?,
        text: to_str(prop(o, "text"), &format!("{what}.text"))?,
        color: read_color(prop(o, "color")),
        fade: some(prop(o, "fade")).map_or(Ok(false), |f| to_bool(f, &format!("{what}.fade")))?,
    }))
}

fn read_segment(v: &Json, what: &str, float: bool) -> R<Option<Segment>> {
    let Some(o) = read_object(v, what)? else { return Ok(None) };
    let w = format!("{what}.threshold");
    Ok(Some(Segment { threshold: some(prop(o, "threshold")).map_or(Ok(0.0), |t| if float { to_float(t, &w) } else { to_int(t, &w, false) })?, text: to_str(prop(o, "text"), &format!("{what}.text"))? }))
}

fn read_display(v: &Json, what: &str, bad: bool) -> R<Option<Display>> {
    let Some(o) = read_object(v, what)? else { return Ok(None) };
    let kind = if bad { Some(some(prop(o, "type")).map_or(Ok("All"), |t| to_enum(t, &BAD_CUT_TYPES, &format!("{what}.type")))?) } else { None };
    Ok(Some(Display { text: to_str(prop(o, "text"), &format!("{what}.text"))?, color: read_color(prop(o, "color")), kind }))
}

/// A null entry makes the config Broken: the judging code would throw.
fn no_nulls<T>(list: Option<Vec<Option<T>>>, what: &str) -> R<Option<Vec<T>>> {
    match list {
        None => Ok(None),
        Some(l) => l.into_iter().map(|x| x.ok_or_else(|| format!("{what}: a null entry"))).collect::<R<Vec<T>>>().map(Some),
    }
}

/// JsonConvert.DeserializeObject<HsvConfigModel>, with HSV's defaults.
pub fn read_config(json: &Json) -> R<Config> {
    let o = match json {
        Json::Obj(_) => json,
        _ => return Err("the config is not a JSON object".into()),
    };
    let get = |k: &str| some(prop(o, k));
    let int = |k: &str, unsigned: bool, d: f64| get(k).map_or(Ok(d), |v| to_int(v, k, unsigned));
    let flt = |k: &str| get(k).map_or(Ok(0.0), |v| to_float(v, k));
    let bol = |k: &str, d: bool| get(k).map_or(Ok(d), |v| to_bool(v, k));
    let vec = |k: &str| get(k).map_or(Ok(None), |v| read_vector(v, k));
    let judgments = |k: &str| get(k).map_or(Ok(None), |v| read_list(v, k, read_judgment));
    let segments = |k: &str, float: bool| get(k).map_or(Ok(None), |v| read_list(v, k, |x, w| read_segment(x, w, float)));
    let displays = |k: &str, bad: bool| get(k).map_or(Ok(None), |v| read_list(v, k, |x, w| read_display(x, w, bad)));
    // The JS's error order: every value in the model's order, then the null entries.
    let (major, minor, patch) = (int("majorVersion", true, 0.0)?, int("minorVersion", true, 0.0)?, int("patchVersion", true, 0.0)?);
    let display_mode = get("displayMode").map_or(Ok("none"), |v| to_enum(v, &DISPLAY_MODES, "displayMode"))?;
    let use_fixed_pos = bol("useFixedPos", false)?;
    let fixed_pos = [flt("fixedPosX")?, flt("fixedPosY")?, flt("fixedPosZ")?];
    let (fixed_position, target_position_offset) = (vec("fixedPosition")?, vec("targetPositionOffset")?);
    let (do_intermediate_updates, assume_max_post_swing) = (bol("doIntermediateUpdates", true)?, bol("assumeMaxPostSwing", false)?);
    let (jl, chl) = (judgments("judgments")?, judgments("chainHeadJudgments")?);
    let chain_link_display = get("chainLinkDisplay").map_or(Ok(None), |v| read_display(v, "chainLinkDisplay", false))?;
    let (bl, al, afl) = (segments("beforeCutAngleJudgments", false)?, segments("accuracyJudgments", false)?, segments("afterCutAngleJudgments", false)?);
    let (td_precision, td_offset) = (int("timeDependenceDecimalPrecision", false, 1.0)?, int("timeDependenceDecimalOffset", false, 2.0)?);
    let tdl = segments("timeDependenceJudgments", true)?;
    let randomize_bad_cut_displays = bol("randomizeBadCutDisplays", true)?;
    let bad = displays("badCutDisplays", true)?;
    let randomize_miss_displays = bol("randomizeMissDisplays", true)?;
    let miss = displays("missDisplays", false)?;
    Ok(Config {
        major,
        minor,
        patch,
        display_mode,
        use_fixed_pos,
        fixed_pos,
        fixed_position,
        target_position_offset,
        do_intermediate_updates,
        assume_max_post_swing,
        judgments: no_nulls(jl, "judgments")?,
        chain_head_judgments: no_nulls(chl, "chainHeadJudgments")?,
        chain_link_display,
        before_cut_angle_judgments: no_nulls(bl, "beforeCutAngleJudgments")?,
        accuracy_judgments: no_nulls(al, "accuracyJudgments")?,
        after_cut_angle_judgments: no_nulls(afl, "afterCutAngleJudgments")?,
        td_precision,
        td_offset,
        td_judgments: no_nulls(tdl, "timeDependenceJudgments")?,
        randomize_bad_cut_displays,
        bad_cut_displays: no_nulls(bad, "badCutDisplays")?,
        randomize_miss_displays,
        miss_displays: no_nulls(miss, "missDisplays")?,
    })
}

fn num(v: f64) -> Json {
    Json::Num(v)
}

fn color_json(c: &[f64; 4]) -> Json {
    Json::Arr(c.iter().map(|&x| num(x)).collect())
}

fn opt_str(s: &Option<String>) -> Option<Json> {
    s.as_ref().map(|t| Json::str(t))
}

/// ConfigLoader.SaveConfig: camelCase, nulls left out, the [Obsolete] fixedPos* not written.
pub fn write_config(c: &Config) -> Json {
    let mut o: Vec<(String, Json)> = Vec::new();
    let mut put = |k: &str, v: Json| o.push((k.to_owned(), v));
    put("majorVersion", num(c.major));
    put("minorVersion", num(c.minor));
    put("patchVersion", num(c.patch));
    let dm = if c.display_mode == "none" { "None".to_owned() } else { c.display_mode[..1].to_uppercase() + &c.display_mode[1..] };
    put("displayMode", Json::Str(dm));
    let v3 = |v: [f64; 3]| Json::Obj(vec![("x".into(), num(v[0])), ("y".into(), num(v[1])), ("z".into(), num(v[2]))]);
    if let Some(p) = c.fixed_position {
        put("fixedPosition", v3(p));
    }
    if let Some(p) = c.target_position_offset {
        put("targetPositionOffset", v3(p));
    }
    put("doIntermediateUpdates", Json::Bool(c.do_intermediate_updates));
    put("assumeMaxPostSwing", Json::Bool(c.assume_max_post_swing));
    // A null text stays: JSON.stringify leaves out only undefined.
    let text = |t: &Option<String>| opt_str(t).unwrap_or(Json::Null);
    let judgment = |x: &Judgment| Json::Obj(vec![("threshold".to_owned(), num(x.threshold)), ("text".into(), text(&x.text)), ("color".into(), color_json(&x.color)), ("fade".into(), Json::Bool(x.fade))]);
    let segment = |x: &Segment| Json::Obj(vec![("threshold".to_owned(), num(x.threshold)), ("text".into(), text(&x.text))]);
    let display = |x: &Display| {
        let mut e = vec![("text".to_owned(), text(&x.text))];
        e.push(("color".into(), color_json(&x.color)));
        if let Some(k) = x.kind {
            e.push(("type".into(), Json::str(k)));
        }
        Json::Obj(e)
    };
    put("judgments", Json::Arr(c.judgments.iter().flatten().map(judgment).collect()));
    put("chainHeadJudgments", Json::Arr(c.chain_head_judgments.iter().flatten().map(judgment).collect()));
    if let Some(d) = &c.chain_link_display {
        put("chainLinkDisplay", Json::Obj(vec![("text".to_owned(), text(&d.text)), ("color".into(), color_json(&d.color))]));
    }
    for (k, l) in [("beforeCutAngleJudgments", &c.before_cut_angle_judgments), ("accuracyJudgments", &c.accuracy_judgments), ("afterCutAngleJudgments", &c.after_cut_angle_judgments)] {
        if let Some(l) = l {
            put(k, Json::Arr(l.iter().map(segment).collect()));
        }
    }
    put("timeDependenceDecimalPrecision", num(c.td_precision));
    put("timeDependenceDecimalOffset", num(c.td_offset));
    if let Some(l) = &c.td_judgments {
        put("timeDependenceJudgments", Json::Arr(l.iter().map(segment).collect()));
    }
    put("randomizeBadCutDisplays", Json::Bool(c.randomize_bad_cut_displays));
    if let Some(l) = &c.bad_cut_displays {
        put("badCutDisplays", Json::Arr(l.iter().map(display).collect()));
    }
    put("randomizeMissDisplays", Json::Bool(c.randomize_miss_displays));
    if let Some(l) = &c.miss_displays {
        put("missDisplays", Json::Arr(l.iter().map(display).collect()));
    }
    Json::Obj(o)
}

fn cmp(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = a[0] - b[0];
    if d != 0.0 {
        return d;
    }
    let d = a[1] - b[1];
    if d != 0.0 {
        return d;
    }
    a[2] - b[2]
}

pub fn version_of(c: &Config) -> [f64; 3] {
    [c.major, c.minor, c.patch]
}

pub fn version_text(v: [f64; 3]) -> String {
    v.iter().map(|x| js_number(*x)).collect::<Vec<_>>().join(".")
}

/// HsvConfigValidation.Validate: the failures (empty: valid). Err: a list is missing (the JS throws).
pub fn validate(c: &Config) -> R<Vec<String>> {
    let mut errors = Vec::new();
    let mut judgments = |list: &Option<Vec<Judgment>>, name: &str| -> R<()> {
        let Some(list) = list else { return Err(format!("{name} is missing")) };
        if list.is_empty() {
            errors.push(format!("{name}: the config contains no judgments; it should specify at least one"));
            return Ok(());
        }
        if list.windows(2).any(|w| !(w[0].threshold > w[1].threshold)) {
            errors.push(format!("{name}: not correctly ordered; they should be ordered from highest to lowest threshold"));
        }
        if list[0].fade {
            errors.push(format!("{name}: the first judgment cannot have fade set to true"));
        }
        if let Some(w) = list.windows(2).find(|w| w[0].threshold == w[1].threshold) {
            errors.push(format!("{name}: a duplicate threshold ({})", js_number(w[1].threshold)));
        }
        Ok(())
    };
    judgments(&c.judgments, "judgments")?;
    judgments(&c.chain_head_judgments, "chainHeadJudgments")?;
    fn segments(errors: &mut Vec<String>, list: &Option<Vec<Segment>>, name: &str, same: &dyn Fn(f64, f64) -> bool) {
        let Some(list) = list.as_ref().filter(|l| l.len() > 1) else { return };
        if list.windows(2).any(|w| !(w[0].threshold > w[1].threshold)) {
            errors.push(format!("{name}: not correctly ordered; they should be ordered from highest to lowest threshold"));
            return;
        }
        if list.windows(2).any(|w| same(w[0].threshold, w[1].threshold)) {
            errors.push(format!("{name}: a duplicate threshold"));
        }
    }
    let eq = |a: f64, b: f64| a == b;
    segments(&mut errors, &c.before_cut_angle_judgments, "beforeCutAngleJudgments", &eq);
    segments(&mut errors, &c.accuracy_judgments, "accuracyJudgments", &eq);
    segments(&mut errors, &c.after_cut_angle_judgments, "afterCutAngleJudgments", &eq);
    if c.td_precision < 0.0 || c.td_precision > 99.0 {
        errors.push("timeDependencyDecimalPrecision is outside the range 0 to 99".into());
    }
    if c.td_offset < 0.0 || c.td_offset > 3.4028234663852886e38f64.log10() {
        errors.push("timeDependencyDecimalOffset value is outside the range 0 to 38".into());
    }
    // Mathf.Approximately
    let approx = |a: f64, b: f64| (b - a).abs() < (1e-6 * a.abs().max(b.abs())).max(1.1754944e-38 * 8.0);
    segments(&mut errors, &c.td_judgments, "timeDependenceJudgments", &approx);
    Ok(errors)
}

/// ConfigMigrator.GetConfigState.
pub fn config_state(c: &Config) -> ConfigState {
    let v = version_of(c);
    if cmp(v, HSV_VERSION) > 0.0 {
        return ConfigState::NewerVersion;
    }
    if cmp(v, MIGRATIONS[0]) < 0.0 {
        return ConfigState::Incompatible;
    }
    if cmp(v, MIGRATIONS[MIGRATIONS.len() - 1]) < 0.0 {
        return ConfigState::NeedsMigration;
    }
    match validate(c) {
        Ok(e) if e.is_empty() => ConfigState::Compatible,
        Ok(_) => ConfigState::ValidationFailed,
        Err(_) => ConfigState::Broken,
    }
}

/// ConfigMigrator.MigrateConfig: every migration of a version >= the config's, then the current version.
pub fn migrate(c: &mut Config) {
    let v = version_of(c);
    // Stable, as Array.prototype.sort: equal thresholds keep their order.
    let by_desc_j = |l: &mut Vec<Judgment>| l.sort_by(|a, b| b.threshold.partial_cmp(&a.threshold).unwrap_or(std::cmp::Ordering::Equal));
    for m in MIGRATIONS {
        if cmp(m, v) < 0.0 {
            continue;
        }
        match version_text(m).as_str() {
            "2.0.0" => {
                c.before_cut_angle_judgments = Some(vec![seg(0.0, "%s")]);
                c.accuracy_judgments = Some(vec![seg(0.0, "%s")]);
                c.after_cut_angle_judgments = Some(vec![seg(0.0, "%s")]);
            }
            "2.1.0" => {
                c.judgments = Some(c.judgments.take().unwrap_or_default().into_iter().filter(|x| x.threshold == 110.0).map(|x| Judgment { threshold: 115.0, ..x }).collect());
                if let Some(a) = c.accuracy_judgments.take() {
                    c.accuracy_judgments = Some(a.into_iter().filter(|s| s.threshold == 10.0).map(|s| Segment { threshold: 15.0, text: s.text }).collect());
                }
            }
            "2.2.3" => c.do_intermediate_updates = true,
            "3.2.0" => {
                if c.use_fixed_pos {
                    c.fixed_position = Some(c.fixed_pos);
                }
            }
            "3.4.0" => {
                if c.chain_head_judgments.as_ref().is_none_or(Vec::is_empty) {
                    c.chain_head_judgments = Some(vec![j(0.0, "%s", WHITE, false)]);
                }
            }
            "3.6.0" => {
                let mut l = c.judgments.take().unwrap_or_default();
                by_desc_j(&mut l);
                c.judgments = Some(l);
                let mut l = c.chain_head_judgments.take().unwrap_or_default();
                by_desc_j(&mut l);
                c.chain_head_judgments = Some(l);
                if let Some(t) = &mut c.td_judgments {
                    t.sort_by(|a, b| b.threshold.partial_cmp(&a.threshold).unwrap_or(std::cmp::Ordering::Equal));
                }
            }
            _ => {}
        }
    }
    [c.major, c.minor, c.patch] = HSV_VERSION;
}

#[derive(Clone, Debug)]
pub struct Loaded {
    pub config: Option<Config>,
    pub state: ConfigState,
    pub error: Option<String>,
    pub warnings: Vec<String>,
    pub migrated: bool,
    /// The version a migrated config was made for.
    pub from: Option<String>,
    pub usable: bool,
}

/// ConfigLoader.GetConfigInfo + TrySelectConfig. A `Json::Str` is the config's text, read leniently.
pub fn load_config(value: &Json) -> Loaded {
    let broken = |e: String| Loaded { config: None, state: ConfigState::Broken, error: Some(e), warnings: Vec::new(), migrated: false, from: None, usable: false };
    let parsed;
    let json = match value {
        Json::Str(text) => match json::parse(&lenient_json(text)) {
            Ok(j) => {
                parsed = j;
                &parsed
            }
            Err(e) => return broken(format!("not valid JSON: {e}")),
        },
        v => v,
    };
    let mut config = match read_config(json) {
        Ok(c) => c,
        Err(e) => return broken(e),
    };
    let mut state = config_state(&config);
    let mut migrated = false;
    let mut from = None;
    if state == ConfigState::NeedsMigration {
        from = Some(version_text(version_of(&config)));
        migrate(&mut config);
        migrated = true;
        state = config_state(&config);
    }
    let warnings = validate(&config).unwrap_or_else(|e| vec![e]);
    Loaded { usable: state == ConfigState::Compatible, config: Some(config), state, error: None, warnings, migrated, from }
}

/// A config state in HSV's words.
pub fn state_description(state: ConfigState, c: Option<&Config>) -> String {
    let v = c.map_or_else(String::new, |c| version_text(version_of(c)));
    match state {
        ConfigState::NewerVersion => format!("Config is too new. Targets version {v}"),
        ConfigState::Compatible => format!("OK - {v}"),
        ConfigState::NeedsMigration => format!("Config made for HSV {v}. Migration possible."),
        ConfigState::ValidationFailed => "Validation failed, please check the file again.".into(),
        ConfigState::Incompatible if v == "0.0.0" => "Config version is missing or set as 0.0.0".into(),
        ConfigState::Incompatible => format!("Config is too old. Targets version {v}"),
        ConfigState::Broken => "Invalid config. Not selectable...".into(),
    }
}

#[derive(Clone, Debug)]
pub struct Details {
    /// 'normal' | 'chainHead' | 'chainLink' | 'bomb'.
    pub gameplay: &'static str,
    pub before: f64,
    pub center: f64,
    pub after: f64,
    pub total: f64,
    pub max: f64,
    pub cut_normal: [f64; 3],
    pub note_position: [f64; 3],
    pub cut_point: [f64; 3],
}

fn inverse_lerp(a: f64, b: f64, v: f64) -> f64 {
    if a != b { ((v - a) / (b - a)).max(0.0).min(1.0) } else { 0.0 }
}

fn default_judgment() -> Judgment {
    Judgment { threshold: 0.0, text: Some("%s".into()), color: WHITE, fade: false }
}

fn pick_judgment(list: &[Judgment], total: f64) -> (Judgment, [f64; 4]) {
    let mut judgment = default_judgment();
    let mut fade = default_judgment();
    for (i, x) in list.iter().enumerate() {
        if x.threshold > total {
            continue;
        }
        judgment = x.clone();
        if i > 0 {
            fade = list[i - 1].clone();
        }
        break;
    }
    let color = if judgment.fade {
        let t = inverse_lerp(judgment.threshold, fade.threshold, total);
        [0, 1, 2, 3].map(|k| judgment.color[k] + (fade.color[k] - judgment.color[k]) * t)
    } else {
        judgment.color
    };
    (judgment, color)
}

fn judge_segment(list: &Option<Vec<Segment>>, score: f64) -> String {
    let Some(list) = list else { return String::new() };
    list.iter().find(|x| score >= x.threshold).map_or_else(String::new, |x| x.text.clone().unwrap_or_default())
}

/// .NET's "N<p>" (invariant culture) as Intl's en-US: group separators, p decimals, half away from zero on the exact
/// value.
fn format_n(v: f64, p: f64) -> String {
    let digits = p.clamp(0.0, 100.0) as usize;
    if !v.is_finite() {
        return if v > 0.0 { "∞".into() } else if v < 0.0 { "-∞".into() } else { "NaN".into() };
    }
    // The exact decimal expansion (an f32's fits in 60 fractional digits), rounded by hand.
    let exact = format!("{:.*}", digits + 160, v.abs());
    let (int, frac) = exact.split_once('.').unwrap_or((&exact, ""));
    let mut ds: Vec<u8> = int.bytes().chain(frac.bytes().take(digits)).map(|c| c - b'0').collect();
    let rest = &frac.as_bytes()[digits.min(frac.len())..];
    if rest.first().is_some_and(|&c| c >= b'5') {
        let mut k = ds.len();
        loop {
            if k == 0 {
                ds.insert(0, 1);
                break;
            }
            k -= 1;
            if ds[k] == 9 {
                ds[k] = 0;
            } else {
                ds[k] += 1;
                break;
            }
        }
    }
    let int_len = ds.len() - digits;
    let int_part: String = ds[..int_len].iter().map(|d| (d + b'0') as char).collect();
    let mut grouped = String::new();
    for (i, ch) in int_part.chars().enumerate() {
        if i > 0 && (int_len - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let frac_part: String = ds[int_len..].iter().map(|d| (d + b'0') as char).collect();
    let zero = ds.iter().all(|&d| d == 0);
    let sign = if v < 0.0 && !zero { "-" } else { "" };
    if digits > 0 {
        format!("{sign}{grouped}.{frac_part}")
    } else {
        format!("{sign}{grouped}")
    }
}

fn td_text(td: f64, c: &Config) -> String {
    let scale = (10f64.powf(c.td_offset)) as f32 as f64;
    format_n((td * scale) as f32 as f64, c.td_precision)
}

/// `token(specifier)` gives the replacement, None keeps "%<specifier>"; a trailing '%' reads a space.
fn format_tokens(text: &str, token: &dyn Fn(char) -> Option<String>) -> String {
    let mut out = String::new();
    let mut rest: Vec<char> = text.chars().collect();
    let find = |r: &[char]| r.iter().position(|&c| c == '%');
    let mut i = find(&rest);
    while let Some(k) = i {
        out.extend(&rest[..k]);
        if rest.len() == k + 1 {
            rest.push(' ');
        }
        let s = rest[k + 1];
        match token(s) {
            Some(r) => out.push_str(&r),
            None => {
                out.push('%');
                out.push(s);
            }
        }
        rest = rest[k + 2..].to_vec();
        i = find(&rest);
    }
    out.extend(rest);
    out
}

fn format_td_segment(text: &str, td: f64, c: &Config) -> String {
    format_tokens(text, &|s| match s {
        't' => Some(td_text(td, c)),
        '%' => Some("%".into()),
        'n' => Some("\n".into()),
        _ => None,
    })
}

fn judge_td_segment(list: &Option<Vec<Segment>>, td: f64, c: &Config) -> String {
    let Some(list) = list else { return String::new() };
    list.iter().find(|x| td >= x.threshold).map_or_else(String::new, |x| x.text.as_deref().map_or_else(String::new, |t| format_td_segment(t, td, c)))
}

/// The same double as JS Math.sqrt(2) / 2.
const SQ: f64 = std::f64::consts::SQRT_2 / 2.0;
const DIRECTIONS: [&str; 8] = ["Up", "UpRight", "Right", "DownRight", "Down", "DownLeft", "Left", "UpLeft"];

fn arrow(d: &str) -> &'static str {
    match d {
        "Up" => "↑",
        "UpRight" => "↗",
        "Right" => "→",
        "DownRight" => "↘",
        "Down" => "↓",
        "DownLeft" => "↙",
        "Left" => "←",
        "UpLeft" => "↖",
        _ => "",
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// DirectionConversion.CalculateOffDirection: the arrow from the cut line toward the note's center line.
pub fn off_direction(cut_normal: [f64; 3], note_position: [f64; 3], cut_point: [f64; 3]) -> &'static str {
    let normals: [(&str, [f64; 3]); 4] = [("Down", [0.0, -1.0, 0.0]), ("DownLeft", [-SQ, -SQ, 0.0]), ("Left", [-1.0, 0.0, 0.0]), ("UpLeft", [-SQ, SQ, 0.0])];
    let mut best = f64::NEG_INFINITY;
    let mut dir = None;
    for (d, n) in normals {
        let v = dot(cut_normal, n).abs();
        if !(v > best) {
            continue;
        }
        best = v;
        dir = Some((d, n));
    }
    let Some((d, n)) = dir else { return "" };
    let to_note = [note_position[0] - cut_point[0], note_position[1] - cut_point[1], note_position[2] - cut_point[2]];
    let k = DIRECTIONS.iter().position(|x| *x == d).unwrap();
    let out = if dot(n, to_note) > 0.0 { d } else if k < 4 { DIRECTIONS[k + 4] } else { DIRECTIONS[k - 4] };
    arrow(out)
}

fn format_judgment(c: &Config, text: &str, d: &Details) -> String {
    let td = d.cut_normal[2].abs();
    format_tokens(text, &|s| {
        Some(match s {
            'b' => js_number(d.before),
            'c' => js_number(d.center),
            'a' => js_number(d.after),
            't' => td_text(td, c),
            'B' => judge_segment(&c.before_cut_angle_judgments, d.before),
            'C' => judge_segment(&c.accuracy_judgments, d.center),
            'A' => judge_segment(&c.after_cut_angle_judgments, d.after),
            'T' => judge_td_segment(&c.td_judgments, td, c),
            'd' => off_direction(d.cut_normal, d.note_position, d.cut_point).into(),
            's' => js_number(d.total),
            'p' => {
                if d.max > 0.0 || d.total != 0.0 {
                    js_number(((d.total / d.max) * 100.0 + 0.5).floor())
                } else {
                    "NaN".into()
                }
            }
            '%' => "%".into(),
            'n' => "\n".into(),
            _ => return None,
        })
    })
}

fn format_by_mode(c: &Config, text: &str, d: &Details) -> String {
    match c.display_mode {
        "format" => format_judgment(c, text, d),
        "textOnly" => text.to_owned(),
        "numeric" => js_number(d.total),
        "scoreOnTop" => format!("{}\n{text}\n", js_number(d.total)),
        "directions" => format!("{text}\n{}\n", off_direction(d.cut_normal, d.note_position, d.cut_point)),
        _ => format!("{text}\n{}\n", js_number(d.total)),
    }
}

/// ScoreJudgment.Judge: (text, color) for a cut's details.
pub fn judge(c: &Config, d: &Details) -> (String, [f64; 4]) {
    if d.gameplay == "normal" || d.gameplay == "chainHead" {
        let list = if d.gameplay == "normal" { &c.judgments } else { &c.chain_head_judgments };
        let (judgment, color) = pick_judgment(list.as_deref().unwrap_or(&[]), d.total);
        return (format_by_mode(c, judgment.text.as_deref().unwrap_or(""), d), color);
    }
    if d.gameplay == "chainLink" {
        let default = Display { text: Some("<u>20</u>".into()), color: WHITE, kind: None };
        let link = c.chain_link_display.as_ref().unwrap_or(&default);
        return (format_by_mode(c, link.text.as_deref().unwrap_or(""), d), link.color);
    }
    (String::new(), WHITE)
}

/// ArrayPicker over the bad-cut / miss displays; None: the game's own sprite. `kind`: 'miss', 'bad' or 'bomb'.
pub fn pick_display<'a>(c: &'a Config, kind: &str, saber_type_ok: bool, ordinal: f64, random: f64) -> Option<&'a Display> {
    let list: Vec<&Display> = if kind == "miss" {
        c.miss_displays.iter().flatten().collect()
    } else {
        let want = match (kind, saber_type_ok) {
            ("bomb", _) => "Bomb",
            (_, true) => "WrongDirection",
            (_, false) => "WrongColor",
        };
        c.bad_cut_displays.iter().flatten().filter(|x| x.kind == Some(want) || x.kind == Some("All")).collect()
    };
    if list.is_empty() {
        return None;
    }
    let randomize = if kind == "miss" { c.randomize_miss_displays } else { c.randomize_bad_cut_displays };
    let n = list.len() as f64;
    // A negative ordinal: list[i] is undefined in JS, no display.
    let i = if randomize { (n - 1.0).min((random * n).floor()) } else { ordinal % n };
    (i >= 0.0).then(|| list[i as usize])
}
