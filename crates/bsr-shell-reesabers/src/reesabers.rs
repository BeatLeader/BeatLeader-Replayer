//! ReeSabers setups as the page keeps them (web/reesabers-setup.js), what reaches the extension module (web/ext.js
//! loadSetup: the slots equipped, their settings, the slots unequipped and the files dropped), and which setup shows
//! (web/reesabers-ui.js: the link's, the replay player's, the viewer's own, or none). No network, no module: the host
//! fetches what [`plan`] names and carries its operations out. Setups serialize as the page's JSON.stringify does, so
//! `?reesetup=` links are the same text in the page and the app.

use bsr_shell_core::json::{js_number, Json};

pub const VERSION: f64 = 1.0;
pub const MAX_GROUPS: usize = 4;
/// The note for a `?reesetup=` that can't be read.
pub const UNREADABLE_LINK: &str = "The link's ReeSabers setup couldn't be read.";

/// An EquipCategory: the preset file root types it takes (ReeSabersRootType), the presets list's Parts bit, its lists,
/// whether the module draws it, why it isn't drawn or where it shows, and its bsr-ext category.
#[derive(Debug)]
pub struct Category {
    pub id: &'static str,
    pub name: &'static str,
    pub roots: &'static [u32],
    pub part: u32,
    pub lists: &'static [&'static str],
    pub drawn: bool,
    pub note: Option<&'static str>,
    pub ext: u8,
}

pub static CATEGORIES: [Category; 7] = [
    Category { id: "sabers", name: "Sabers", roots: &[0], part: 1, lists: &["leftSabers", "rightSabers"], drawn: true, note: None, ext: 0 },
    Category { id: "notes", name: "Notes", roots: &[7, 8, 9, 10, 11, 13], part: 2, lists: &["leftNotes", "rightNotes"], drawn: true, note: None, ext: 5 },
    Category { id: "bombs", name: "Bombs", roots: &[12], part: 4, lists: &["bombs"], drawn: true, note: None, ext: 6 },
    Category { id: "controllers", name: "Controllers", roots: &[1], part: 8, lists: &["leftControllers", "rightControllers"], drawn: false, note: Some("Replays don't record the controllers."), ext: 1 },
    Category { id: "menu", name: "Menu", roots: &[4, 5, 6], part: 16, lists: &["leftMenu", "rightMenu"], drawn: false, note: Some("Menu pointers show only in menus and the pause screen."), ext: 2 },
    Category { id: "platform", name: "Platform", roots: &[2], part: 32, lists: &["platform"], drawn: true, note: None, ext: 3 },
    Category { id: "headset", name: "Headset", roots: &[3], part: 64, lists: &["headset"], drawn: true, note: Some("Shows in the free camera and mirrors, never in first person."), ext: 4 },
];

/// A SetupDocument list; `hand` is the module slot's (notes: left = color A).
#[derive(Debug)]
pub struct List {
    pub key: &'static str,
    pub category: &'static str,
    pub name: &'static str,
    pub hand: u8,
}

/// The SetupDocument's lists in its order.
pub static LISTS: [List; 11] = [
    List { key: "leftSabers", category: "sabers", name: "Left saber", hand: 0 },
    List { key: "rightSabers", category: "sabers", name: "Right saber", hand: 1 },
    List { key: "leftNotes", category: "notes", name: "Left notes (color A)", hand: 0 },
    List { key: "rightNotes", category: "notes", name: "Right notes (color B)", hand: 1 },
    List { key: "bombs", category: "bombs", name: "Bombs", hand: 0 },
    List { key: "leftControllers", category: "controllers", name: "Left controller", hand: 0 },
    List { key: "rightControllers", category: "controllers", name: "Right controller", hand: 1 },
    List { key: "leftMenu", category: "menu", name: "Left menu", hand: 0 },
    List { key: "rightMenu", category: "menu", name: "Right menu", hand: 1 },
    List { key: "platform", category: "platform", name: "Platform", hand: 0 },
    List { key: "headset", category: "headset", name: "Headset", hand: 0 },
];

impl List {
    pub fn category(&self) -> &'static Category {
        category_of(self.category).expect("every list has its category")
    }
}

/// ReeSabersTags: bit, name.
pub const TAGS: [(u32, &str); 5] = [(1, "Minimal"), (2, "For videos"), (4, "GPU heavy"), (8, "Recreation"), (16, "Scenery")];
/// RootType names by value.
pub const ROOT_NAMES: [&str; 14] = ["Saber", "Controller", "Platform", "Headset", "Menu pointer", "Menu laser", "Menu cursor", "Note body", "Note arrow", "Note dot", "Chain head", "Chain link", "Bomb", "Chain tail"];
/// ColorTransformType.
pub const COLOR_TYPES: [&str; 4] = ["Original", "Hue override", "Hue shift", "Notes color"];
/// NotesColorSource.
pub const COLOR_SOURCES: [&str; 4] = ["Same hand", "Opposite hand", "Left", "Right"];
/// The color mode that shows the color source.
pub const NOTES_COLOR: u8 = 3;

/// The mod's editor input of a value: `slider` the slider's range, `field` the range a typed value may take, `percent`
/// shown as value * 100, `types` the color modes that show it (None: all).
#[derive(Debug)]
pub struct Input {
    pub key: &'static str,
    pub label: &'static str,
    pub slider: [f64; 2],
    pub field: [f64; 2],
    pub percent: bool,
    pub types: Option<&'static [u8]>,
}

pub const COLOR_INPUTS: [Input; 5] = [
    Input { key: "fakeGlowMultiplier", label: "Glow", slider: [0.0, 1.0], field: [0.0, 2.0], percent: true, types: None },
    Input { key: "hue", label: "Hue", slider: [0.0, 1.0], field: [0.0, 1.0], percent: false, types: Some(&[1, 2]) },
    Input { key: "saturation", label: "Saturation", slider: [0.0, 1.0], field: [0.0, 5.0], percent: false, types: Some(&[1, 2]) },
    Input { key: "value", label: "Value", slider: [0.0, 1.0], field: [0.0, 1.0], percent: false, types: Some(&[1, 2]) },
    Input { key: "hueShiftPerSecond", label: "Hue scroll", slider: [-1.0, 1.0], field: [-2.0, 2.0], percent: false, types: Some(&[1, 2]) },
];

pub const TWEAKS: [(&str, &str); 7] = [
    ("scaleMultiplier", "Scale"),
    ("thicknessMultiplier", "Thickness"),
    ("blurMultiplier", "Motion blur"),
    ("trailLengthMultiplier", "Trail length"),
    ("trailWidthMultiplier", "Tip trail width"),
    ("particlesCountMultiplier", "Particles count"),
    ("distortionMultiplier", "Distortion"),
];
pub const TWEAK_MAX: f64 = 10.0;

const fn tweak(key: &'static str, label: &'static str, slider: [f64; 2], min: f64) -> Input {
    Input { key, label, slider, field: [min, TWEAK_MAX], percent: true, types: None }
}

pub const TWEAK_INPUTS: [Input; 7] = [
    tweak("scaleMultiplier", "Scale", [0.1, 2.0], 0.01),
    tweak("thicknessMultiplier", "Thickness", [0.0, 1.0], 0.0),
    tweak("blurMultiplier", "Motion blur", [0.0, 1.0], 0.0),
    tweak("trailLengthMultiplier", "Trail length", [0.0, 2.0], 0.0),
    tweak("trailWidthMultiplier", "Tip trail width", [0.0, 2.0], 0.0),
    tweak("particlesCountMultiplier", "Particles count", [0.0, 2.0], 0.0),
    tweak("distortionMultiplier", "Distortion", [0.0, 2.0], 0.0),
];

pub const VISIBILITY_FLAGS: [(&str, &str); 7] = [
    ("hmd", "Headset view"),
    ("desktop", "Desktop view"),
    ("reflections", "Reflections"),
    ("inGame", "In songs"),
    ("inMenu", "In the menu"),
    ("inVR", "In VR"),
    ("inFPFC", "In FPFC"),
];

pub fn list_index(key: &str) -> Option<usize> {
    LISTS.iter().position(|l| l.key == key)
}

pub fn list_of(key: &str) -> Option<&'static List> {
    LISTS.iter().find(|l| l.key == key)
}

pub fn category_of(id: &str) -> Option<&'static Category> {
    CATEGORIES.iter().find(|c| c.id == id)
}

/// The category a preset file of this root type goes into: an integer one of the categories takes.
pub fn category_of_root(root_type: Option<&Json>) -> Option<&'static Category> {
    match root_type {
        Some(Json::Num(n)) if is_integer(*n) => CATEGORIES.iter().find(|c| c.roots.iter().any(|&r| f64::from(r) == *n)),
        _ => None,
    }
}

/// The presets list's Parts bits: bit, name.
pub fn parts() -> impl Iterator<Item = (u32, &'static str)> {
    CATEGORIES.iter().map(|c| (c.part, c.name))
}

// ---- JavaScript's conversions, as the page applies them to whatever the server or a link gives

/// WhiteSpace and LineTerminator (String.prototype.trim, Number(string)).
fn js_space(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
}

fn js_trim(s: &str) -> &str {
    s.trim_matches(js_space)
}

/// JS Number(string).
fn str_to_number(s: &str) -> f64 {
    let t = js_trim(s);
    if t.is_empty() {
        return 0.0;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let b = t.as_bytes();
    if b.len() > 2 && b[0] == b'0' {
        let radix = match b[1] {
            b'x' | b'X' => 16,
            b'o' | b'O' => 8,
            b'b' | b'B' => 2,
            _ => 0,
        };
        if radix != 0 {
            let d = &t[2..];
            if !d.chars().all(|c| c.is_digit(radix)) {
                return f64::NAN;
            }
            return u128::from_str_radix(d, radix).map_or_else(|_| d.chars().fold(0.0, |v, c| v * f64::from(radix) + f64::from(c.to_digit(radix).unwrap())), |v| v as f64);
        }
    }
    // Rust's float grammar without inf / nan is StrDecimalLiteral's.
    if b.iter().all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'e' | b'E' | b'+' | b'-')) {
        t.parse().unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

/// `typeof v === 'object'` for a value that isn't null.
fn is_object(v: &Json) -> bool {
    matches!(v, Json::Obj(_) | Json::Arr(_))
}

/// `v.key`: only objects have the setup's keys.
fn prop<'a>(v: Option<&'a Json>, key: &str) -> Option<&'a Json> {
    v.and_then(|v| v.get(key))
}

/// A finite number, or a non-blank string that converts to one; else `d`.
fn num(v: Option<&Json>, d: f64) -> f64 {
    match v {
        Some(Json::Num(n)) if n.is_finite() => *n,
        Some(Json::Str(s)) if !js_trim(s).is_empty() => {
            let n = str_to_number(s);
            if n.is_finite() { n } else { d }
        }
        _ => d,
    }
}

fn clamp(v: Option<&Json>, lo: f64, hi: f64, d: f64) -> f64 {
    num(v, d).max(lo).min(hi)
}

fn is_integer(n: f64) -> bool {
    n.is_finite() && n.trunc() == n
}

fn enum_of(v: Option<&Json>) -> u8 {
    let n = num(v, 0.0);
    if is_integer(n) && (0.0..=3.0).contains(&n) { n as u8 } else { 0 }
}

fn boolean(v: Option<&Json>, d: bool) -> bool {
    match v {
        Some(Json::Bool(b)) => *b,
        _ => d,
    }
}

/// Number.MAX_SAFE_INTEGER.
const MAX_SAFE: f64 = 9_007_199_254_740_991.0;

/// A positive safe integer: the portal's ids.
fn is_id(n: f64) -> bool {
    is_integer(n) && n > 0.0 && n <= MAX_SAFE
}

/// A preset or file id as it comes in (a number or its text): a positive safe integer.
pub fn id_of(v: Option<&Json>) -> Option<f64> {
    let n = num(v, f64::NAN);
    is_id(n).then_some(n)
}

fn id(v: Option<&Json>) -> Option<f64> {
    id_of(v)
}

/// A strict id: a number that is a positive safe integer.
fn strict_id(v: Option<&Json>) -> Option<f64> {
    match v {
        Some(Json::Num(n)) if is_id(*n) => Some(*n),
        _ => None,
    }
}

/// A preset record as it comes in (the presets list, /reepreset/<id>/viewer, a setup answer's `presets`) with numbers
/// for its ids and root types: `{id, name, author, files: [{id, name, rootType, link}]}`, None without a valid id. Files
/// without a valid id are left out; a root type no category takes is null. Absent values stay absent.
pub fn normalize_record(p: &Json) -> Option<Json> {
    if !is_object(p) {
        return None;
    }
    let pid = id(p.get("id"))?;
    let copy = |out: &mut Vec<(String, Json)>, v: &Json, key: &str| {
        if let Some(x) = v.get(key) {
            out.push((key.to_owned(), x.clone()));
        }
    };
    let files = p
        .get("files")
        .and_then(Json::as_array)
        .unwrap_or(&[])
        .iter()
        .filter(|f| is_object(f))
        .filter_map(|f| {
            let fid = id(f.get("id"))?;
            let root = num(f.get("rootType"), f64::NAN);
            let mut out = vec![("id".to_owned(), Json::Num(fid))];
            copy(&mut out, f, "name");
            out.push(("rootType".to_owned(), if category_of_root(Some(&Json::Num(root))).is_some() { Json::Num(root) } else { Json::Null }));
            copy(&mut out, f, "link");
            Some(Json::Obj(out))
        })
        .collect();
    let mut out = vec![("id".to_owned(), Json::Num(pid))];
    copy(&mut out, p, "name");
    copy(&mut out, p, "author");
    out.push(("files".to_owned(), Json::Arr(files)));
    Some(Json::Obj(out))
}

// ---- the setup

/// ColorControllerSettings.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorSettings {
    /// ColorTransformType ([`COLOR_TYPES`]).
    pub kind: u8,
    pub hue: f64,
    pub saturation: f64,
    pub value: f64,
    pub hue_shift_per_second: f64,
    pub fake_glow_multiplier: f64,
    /// NotesColorSource ([`COLOR_SOURCES`]).
    pub color_source: u8,
}

impl ColorSettings {
    /// ColorControllerSettings.Identity.
    pub const IDENTITY: ColorSettings = ColorSettings { kind: 0, hue: 0.0, saturation: 1.0, value: 1.0, hue_shift_per_second: 0.0, fake_glow_multiplier: 1.0, color_source: 0 };

    pub fn normalize(c: Option<&Json>) -> ColorSettings {
        let s = c.filter(|c| is_object(c));
        ColorSettings {
            kind: enum_of(prop(s, "type")),
            hue: clamp(prop(s, "hue"), -1.0, 1.0, 0.0),
            saturation: clamp(prop(s, "saturation"), 0.0, 10.0, 1.0),
            value: clamp(prop(s, "value"), 0.0, 10.0, 1.0),
            hue_shift_per_second: clamp(prop(s, "hueShiftPerSecond"), -10.0, 10.0, 0.0),
            fake_glow_multiplier: clamp(prop(s, "fakeGlowMultiplier"), 0.0, 10.0, 1.0),
            color_source: enum_of(prop(s, "colorSource")),
        }
    }

    fn entries(&self) -> Vec<(String, Json)> {
        [
            ("type", Json::Num(f64::from(self.kind))),
            ("hue", Json::Num(self.hue)),
            ("saturation", Json::Num(self.saturation)),
            ("value", Json::Num(self.value)),
            ("hueShiftPerSecond", Json::Num(self.hue_shift_per_second)),
            ("fakeGlowMultiplier", Json::Num(self.fake_glow_multiplier)),
            ("colorSource", Json::Num(f64::from(self.color_source))),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect()
    }

    pub fn to_json(&self) -> Json {
        Json::Obj(self.entries())
    }
}

/// TweaksConfig: the multipliers in [`TWEAKS`] order.
#[derive(Clone, Debug, PartialEq)]
pub struct Tweaks(pub [f64; 7]);

impl Tweaks {
    pub const IDENTITY: Tweaks = Tweaks([1.0; 7]);

    pub fn normalize(t: Option<&Json>) -> Tweaks {
        let s = t.filter(|t| is_object(t));
        Tweaks(TWEAKS.map(|(k, _)| clamp(prop(s, k), 0.0, TWEAK_MAX, 1.0)))
    }

    fn entries(&self) -> Vec<(String, Json)> {
        TWEAKS.iter().zip(self.0).map(|((k, _), v)| ((*k).to_owned(), Json::Num(v))).collect()
    }

    pub fn to_json(&self) -> Json {
        Json::Obj(self.entries())
    }
}

/// VisibilitySettings.
#[derive(Clone, Debug, PartialEq)]
pub struct Visibility {
    /// 0 Simple, 1 Advanced.
    pub mode: u8,
    pub hmd: bool,
    pub desktop: bool,
    pub reflections: bool,
    /// A Unity layer 0-31; None: the mod's default (Saber).
    pub layer_override: Option<u8>,
    pub in_game: bool,
    pub in_menu: bool,
    pub in_vr: bool,
    pub in_fpfc: bool,
}

impl Visibility {
    /// VisibilitySettings.Everything.
    pub const EVERYTHING: Visibility = Visibility { mode: 0, hmd: true, desktop: true, reflections: true, layer_override: None, in_game: true, in_menu: true, in_vr: true, in_fpfc: true };

    pub fn normalize(v: Option<&Json>) -> Visibility {
        let Some(v) = v.filter(|v| is_object(v)) else { return Visibility::EVERYTHING };
        let d = Visibility::EVERYTHING;
        let v = Some(v);
        let layer = num(prop(v, "layerOverride"), f64::NAN);
        Visibility {
            mode: u8::from(prop(v, "mode") == Some(&Json::Num(1.0))),
            hmd: boolean(prop(v, "hmd"), d.hmd),
            desktop: boolean(prop(v, "desktop"), d.desktop),
            reflections: boolean(prop(v, "reflections"), d.reflections),
            layer_override: (is_integer(layer) && (0.0..=31.0).contains(&layer)).then_some(layer as u8),
            in_game: boolean(prop(v, "inGame"), d.in_game),
            in_menu: boolean(prop(v, "inMenu"), d.in_menu),
            in_vr: boolean(prop(v, "inVR"), d.in_vr),
            in_fpfc: boolean(prop(v, "inFPFC"), d.in_fpfc),
        }
    }

    fn entries(&self) -> Vec<(String, Json)> {
        [
            ("mode", Json::Num(f64::from(self.mode))),
            ("hmd", Json::Bool(self.hmd)),
            ("desktop", Json::Bool(self.desktop)),
            ("reflections", Json::Bool(self.reflections)),
            ("layerOverride", self.layer_override.map_or(Json::Null, |l| Json::Num(f64::from(l)))),
            ("inGame", Json::Bool(self.in_game)),
            ("inMenu", Json::Bool(self.in_menu)),
            ("inVR", Json::Bool(self.in_vr)),
            ("inFPFC", Json::Bool(self.in_fpfc)),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v))
        .collect()
    }

    pub fn to_json(&self) -> Json {
        Json::Obj(self.entries())
    }
}

/// ModuleGroupConfig: a preset file and its settings. Ids are positive integers, kept as JS numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub preset_id: f64,
    pub file_id: f64,
    pub color: ColorSettings,
    pub tweaks: Tweaks,
    pub ignore_smoothing: bool,
    pub visibility: Visibility,
}

impl Group {
    /// None when it names no preset file.
    pub fn normalize(g: &Json) -> Option<Group> {
        if !is_object(g) {
            return None;
        }
        let g = Some(g);
        Some(Group {
            preset_id: id(prop(g, "presetId"))?,
            file_id: id(prop(g, "fileId"))?,
            color: ColorSettings::normalize(prop(g, "colorSettings")),
            tweaks: Tweaks::normalize(prop(g, "tweaks")),
            ignore_smoothing: prop(g, "ignoreSmoothing") == Some(&Json::Bool(true)),
            visibility: Visibility::normalize(prop(g, "visibility")),
        })
    }

    /// A group the page adds: the identity, but in the notes' colors of the same hand.
    pub fn new(preset_id: &Json, file_id: &Json) -> Option<Group> {
        let mut g = Group::normalize(&Json::Obj(vec![("presetId".into(), preset_id.clone()), ("fileId".into(), file_id.clone())]))?;
        g.color.kind = NOTES_COLOR;
        Some(g)
    }

    pub fn to_json(&self) -> Json {
        Json::Obj(vec![
            ("presetId".into(), Json::Num(self.preset_id)),
            ("fileId".into(), Json::Num(self.file_id)),
            ("colorSettings".into(), self.color.to_json()),
            ("tweaks".into(), self.tweaks.to_json()),
            ("ignoreSmoothing".into(), Json::Bool(self.ignore_smoothing)),
            ("visibility".into(), self.visibility.to_json()),
        ])
    }

    /// The module's settings of the group's slot.
    pub fn settings_json(&self) -> String {
        Json::Obj(vec![
            ("colorSettings".into(), self.color.to_json()),
            ("tweaks".into(), self.tweaks.to_json()),
            ("ignoreSmoothing".into(), Json::Bool(self.ignore_smoothing)),
            ("visibility".into(), self.visibility.to_json()),
        ])
        .stringify()
    }

    /// For a link: the values that differ from the defaults only.
    fn compact(&self) -> Json {
        let changed = |now: Vec<(String, Json)>, identity: Vec<(String, Json)>| -> Vec<(String, Json)> { now.into_iter().zip(identity).filter(|((_, x), (_, d))| x != d).map(|(e, _)| e).collect() };
        let mut out = vec![("presetId".to_owned(), Json::Num(self.preset_id)), ("fileId".to_owned(), Json::Num(self.file_id))];
        for (key, entries) in [
            ("colorSettings", changed(self.color.entries(), ColorSettings::IDENTITY.entries())),
            ("tweaks", changed(self.tweaks.entries(), Tweaks::IDENTITY.entries())),
            ("visibility", changed(self.visibility.entries(), Visibility::EVERYTHING.entries())),
        ] {
            if !entries.is_empty() {
                out.push((key.to_owned(), Json::Obj(entries)));
            }
        }
        if self.ignore_smoothing {
            out.push(("ignoreSmoothing".to_owned(), Json::Bool(true)));
        }
        Json::Obj(out)
    }
}

/// A SetupDocument, normalized: every list ([`LISTS`] order) at most [`MAX_GROUPS`] groups.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Setup {
    pub lists: [Vec<Group>; 11],
}

impl Setup {
    /// Every list present, at most MAX_GROUPS groups each, the groups normalized; unknown lists dropped.
    pub fn normalize(doc: Option<&Json>) -> Setup {
        let mut out = Setup::default();
        let eq = doc.filter(|d| is_object(d)).and_then(|d| d.get("equipped")).filter(|e| is_object(e));
        for (i, l) in LISTS.iter().enumerate() {
            if let Some(Json::Arr(a)) = prop(eq, l.key) {
                out.lists[i] = a.iter().filter_map(Group::normalize).take(MAX_GROUPS).collect();
            }
        }
        out
    }

    pub fn list(&self, key: &str) -> &[Group] {
        list_index(key).map_or(&[], |i| &self.lists[i])
    }

    pub fn to_json(&self) -> Json {
        let equipped = LISTS.iter().zip(&self.lists).map(|(l, g)| (l.key.to_owned(), Json::Arr(g.iter().map(Group::to_json).collect()))).collect();
        Json::Obj(vec![("version".into(), Json::Num(VERSION)), ("equipped".into(), Json::Obj(equipped))])
    }

    pub fn is_empty(&self) -> bool {
        self.lists.iter().all(Vec::is_empty)
    }

    pub fn group_count(&self) -> usize {
        self.lists.iter().map(Vec::len).sum()
    }

    pub fn has_sabers(&self) -> bool {
        !self.list("leftSabers").is_empty() || !self.list("rightSabers").is_empty()
    }

    /// The categories the setup fills that the module doesn't draw yet, lowercase.
    pub fn not_drawn(&self) -> Vec<String> {
        CATEGORIES.iter().filter(|c| !c.drawn && c.lists.iter().any(|k| !self.list(k).is_empty())).map(|c| c.name.to_lowercase()).collect()
    }

    /// The preset ids the setup names, first use first.
    pub fn preset_ids(&self) -> Vec<f64> {
        let mut ids = Vec::new();
        for g in self.lists.iter().flatten() {
            if !ids.contains(&g.preset_id) {
                ids.push(g.preset_id);
            }
        }
        ids
    }

    /// Without the groups of these presets (the portal doesn't have them).
    pub fn without_presets(&self, ids: &[f64]) -> Setup {
        let mut out = self.clone();
        for l in &mut out.lists {
            l.retain(|g| !ids.contains(&g.preset_id));
        }
        out
    }
}

pub fn normalize_setup(doc: Option<&Json>) -> Setup {
    Setup::normalize(doc)
}

// ---- links: ?reesetup=<base64url of the setup's JSON> and ?reesaber=<id>[.<fileId>],...

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn base64url(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for k in 0..=c.len() {
            out.push(B64[(n >> (18 - 6 * k) & 63) as usize] as char);
        }
    }
    out
}

/// atob's forgiving-base64 decode (standard alphabet).
fn atob(text: &str) -> Option<Vec<u8>> {
    let mut d: Vec<u8> = text.bytes().filter(|b| !matches!(b, b'\t' | b'\n' | 0x0c | b'\r' | b' ')).collect();
    if d.len() % 4 == 0 {
        if d.ends_with(b"==") {
            d.truncate(d.len() - 2);
        } else if d.ends_with(b"=") {
            d.truncate(d.len() - 1);
        }
    }
    if d.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(d.len() * 3 / 4);
    let (mut buf, mut bits) = (0u32, 0);
    for c in d {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        buf = (buf << 6) | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// A setup for a link: base64url of its JSON (UTF-8), empty lists and default values left out.
pub fn encode_setup(setup: &Setup) -> String {
    let equipped = LISTS.iter().zip(&setup.lists).filter(|(_, g)| !g.is_empty()).map(|(l, g)| (l.key.to_owned(), Json::Arr(g.iter().map(Group::compact).collect()))).collect();
    let text = Json::Obj(vec![("version".into(), Json::Num(VERSION)), ("equipped".into(), Json::Obj(equipped))]).stringify();
    base64url(text.as_bytes())
}

/// None for anything that isn't an encoded setup, another version included.
pub fn decode_setup(text: &str) -> Option<Setup> {
    if !text.is_ascii() {
        return None;
    }
    let t = text.replace('-', "+").replace('_', "/");
    let padded = format!("{t}{}", "=".repeat((4 - t.len() % 4) % 4));
    let bytes = atob(&padded)?;
    // TextDecoder drops a byte order mark.
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let doc = bsr_shell_core::json::parse(&String::from_utf8_lossy(bytes)).ok()?;
    (is_object(&doc) && doc.get("version") == Some(&Json::Num(VERSION)) && doc.get("equipped").is_some_and(is_object)).then(|| Setup::normalize(Some(&doc)))
}

/// `?reesaber=` entry: a preset, and one of its files (None: every file).
#[derive(Clone, Debug, PartialEq)]
pub struct PresetEntry {
    pub preset_id: f64,
    pub file_id: Option<f64>,
}

/// `?reesaber=<id>[.<fileId>][,<id>[.<fileId>]...]`; an entry of another form, or whose ids aren't positive safe
/// integers, is left out.
pub fn parse_reesaber_param(text: Option<&str>) -> Vec<PresetEntry> {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    text.unwrap_or("")
        .split(',')
        .map(js_trim)
        .filter_map(|s| {
            let (p, f) = s.split_once('.').map_or((s, None), |(p, f)| (p, Some(f)));
            (digits(p) && f.is_none_or(digits)).then(|| PresetEntry { preset_id: str_to_number(p), file_id: f.map(str_to_number) })
        })
        .filter(|e| is_id(e.preset_id) && e.file_id.is_none_or(is_id))
        .collect()
}

/// Whose setup shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Player,
    Mine,
    None,
}

/// The sources with the page's labels.
pub const SOURCES: [(Source, &str); 3] = [(Source::Player, "Player's"), (Source::Mine, "Mine"), (Source::None, "None")];

impl Source {
    pub fn key(self) -> &'static str {
        match self {
            Source::Player => "player",
            Source::Mine => "mine",
            Source::None => "none",
        }
    }

    pub fn parse(key: &str) -> Option<Source> {
        SOURCES.iter().map(|(s, _)| *s).find(|s| s.key() == key)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reesetup {
    Source(Source),
    Setup(Setup),
    /// A truncated or broken link, another version.
    Unreadable,
}

/// `?reesetup=`: player | mine | none, else an encoded setup, else unreadable; None when absent.
pub fn parse_reesetup_param(text: Option<&str>) -> Option<Reesetup> {
    let t = js_trim(text.unwrap_or(""));
    if t.is_empty() {
        return None;
    }
    if let Some(s) = Source::parse(t) {
        return Some(Reesetup::Source(s));
    }
    Some(decode_setup(t).map_or(Reesetup::Unreadable, Reesetup::Setup))
}

/// The files of a preset (a [`normalize_record`] record) a list takes.
pub fn files_for<'a>(preset: &'a Json, list_key: &str) -> Vec<&'a Json> {
    let Some(cat) = list_of(list_key).map(List::category) else { return Vec::new() };
    let Some(Json::Arr(files)) = preset.get("files") else { return Vec::new() };
    files.iter().filter(|f| cat.roots.iter().any(|&r| f.get("rootType") == Some(&Json::Num(f64::from(r))))).collect()
}

/// A viewer record by preset id.
fn record<'a>(records: &'a [(f64, Json)], id: f64) -> Option<&'a Json> {
    records.iter().find(|(k, _)| *k == id).map(|(_, r)| r)
}

/// A setup from whole presets (`?reesaber=`): each picked file, or each of a preset's files, in its category's lists
/// (both hands, as [`Group::new`]); a list an earlier entry filled keeps it. `records`: [`normalize_record`] records by
/// preset id; a record or file without a valid id is skipped.
pub fn setup_from_presets(entries: &[PresetEntry], records: &[(f64, Json)]) -> Setup {
    let mut setup = Setup::default();
    for e in entries {
        let Some(p) = record(records, e.preset_id) else { continue };
        let (Some(pid), Some(Json::Arr(files))) = (strict_id(p.get("id")), p.get("files")) else { continue };
        for f in files {
            let Some(fid) = strict_id(f.get("id")).filter(|&id| e.file_id.is_none_or(|want| want == id)) else { continue };
            let Some(cat) = category_of_root(f.get("rootType")) else { continue };
            for key in cat.lists {
                let i = list_index(key).unwrap();
                if setup.lists[i].is_empty() {
                    setup.lists[i].extend(Group::new(&Json::Num(pid), &Json::Num(fid)));
                }
            }
        }
    }
    setup
}

/// The server's 400 answers, worded for the page.
const SAVE_HINTS: [(&[&str], &str); 6] = [
    (&["version"], "The page sent a setup version the server does not take: reload the page."),
    (&["group"], "Each list takes at most 4 groups."),
    (&["not published", "removed", "taken down", "mismatch", "not found"], "A preset or file in the setup is not on the portal any more, or the file belongs to another preset: pick it again."),
    (&["tab", "root", "category", "list"], "A file is in a list of another kind (a note preset in a saber list, say): move it to its own list."),
    (&["support"], "Saving a setup to the profile is for BeatLeader supporters."),
    (&["ban"], "This account can not save setups."),
];

/// The hint for a refused save ("" when none fits).
pub fn save_hint(message: &str) -> &'static str {
    let m = message.to_ascii_lowercase();
    SAVE_HINTS.iter().find(|(words, _)| words.iter().any(|w| m.contains(w))).map_or("", |(_, hint)| hint)
}

// ---- which setup shows

/// What the page's link sets.
#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Setup { setup: Setup, text: String },
    /// `?reesaber=`: until its presets' records are in ([`Link::resolve`]).
    Pending { entries: Vec<PresetEntry>, text: String },
    Source { source: Source, text: String },
}

impl Link {
    /// A setup from `?reesetup=` first, then `?reesaber=`'s presets, then `?reesetup=`'s source; and
    /// [`UNREADABLE_LINK`] when `?reesetup=` can't be read (the rest still applies).
    pub fn read(reesetup: Option<&str>, reesaber: Option<&str>) -> (Option<Link>, Option<&'static str>) {
        let setup = parse_reesetup_param(reesetup);
        let error = matches!(setup, Some(Reesetup::Unreadable)).then_some(UNREADABLE_LINK);
        if let Some(Reesetup::Setup(setup)) = setup {
            return (Some(Link::Setup { setup, text: "a shared setup".into() }), error);
        }
        let entries = parse_reesaber_param(reesaber);
        if !entries.is_empty() {
            return (Some(Link::Pending { entries, text: format!("?reesaber={}", reesaber.unwrap_or("")) }), error);
        }
        match setup {
            Some(Reesetup::Source(source)) => (Some(Link::Source { source, text: format!("?reesetup={}", source.key()) }), error),
            _ => (None, error),
        }
    }

    pub fn text(&self) -> &str {
        match self {
            Link::Setup { text, .. } | Link::Pending { text, .. } | Link::Source { text, .. } => text,
        }
    }

    /// A pending link's setup from its presets' records (those that loaded); the error when it draws nothing.
    pub fn resolve(&mut self, records: &[(f64, Json)]) -> Option<String> {
        let Link::Pending { entries, text } = self else { return None };
        let setup = setup_from_presets(entries, records);
        let error = setup.is_empty().then(|| format!("{text}: no preset file to draw"));
        *self = Link::Setup { setup, text: std::mem::take(text) };
        error
    }
}

/// The replay player's saved setup.
#[derive(Clone, Debug, PartialEq)]
pub enum PlayerSetup {
    Loading,
    Setup(Setup),
    /// None saved, or the request failed.
    Missing,
}

/// Where the setup that shows comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Link,
    Player,
    Mine,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shown<'a> {
    /// The link's presets or the player's setup are still loading.
    Wait,
    /// The base game's.
    Nothing,
    Setup(&'a Setup, Origin),
}

/// The source in effect: the link's, else the setting (`reesabersSource`), else the player's.
pub fn source_of(link: Option<&Link>, setting: Option<&Json>) -> Source {
    if let Some(Link::Source { source, .. }) = link {
        return *source;
    }
    setting.and_then(Json::as_str).and_then(Source::parse).unwrap_or(Source::Player)
}

/// The setup that shows. `game_view`: the game's view takes only the link's. `player`: None without a replay player.
/// `mine`: the `reesabersSetup` setting, normalized.
pub fn effective<'a>(link: Option<&'a Link>, game_view: bool, source: Source, player: Option<&'a PlayerSetup>, mine: &'a Setup) -> Shown<'a> {
    match link {
        Some(Link::Setup { setup, .. }) => return Shown::Setup(setup, Origin::Link),
        Some(Link::Pending { .. }) => return Shown::Wait,
        _ => {}
    }
    if game_view || source == Source::None {
        return Shown::Nothing;
    }
    if source == Source::Player {
        match player {
            Some(PlayerSetup::Loading) => return Shown::Wait,
            Some(PlayerSetup::Setup(s)) => return Shown::Setup(s, Origin::Player),
            _ => {}
        }
    }
    if mine.is_empty() { Shown::Nothing } else { Shown::Setup(mine, Origin::Mine) }
}

// ---- the module's slots

/// What one player's module was given.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Applied {
    /// A module is set (it may have failed since).
    pub module: bool,
    /// The files sent, by file id.
    pub assets: Vec<f64>,
    /// Files this module couldn't read (its answer to the file logged an error), with that error: not sent to it again.
    pub unreadable: Vec<(f64, String)>,
    /// By slot key (`category/hand/index`), in the order first equipped.
    pub slots: Vec<(String, AppliedSlot)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppliedSlot {
    pub category: u8,
    pub hand: u8,
    pub index: u8,
    pub file_id: f64,
    pub settings: String,
}

/// The player's extension calls, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// No module any more.
    Stop,
    /// The module (loaded fresh) replaces any earlier one.
    Start,
    /// A preset file's bytes (`file` is its viewer record entry: `link`, `name`), keyed by its id.
    Asset { file_id: f64, file: Json },
    Unequip { category: u8, hand: u8, index: u8 },
    Equip { category: u8, hand: u8, index: u8, file_id: f64, settings: String },
    Settings { category: u8, hand: u8, index: u8, settings: String },
    DropAsset { file_id: f64 },
}

/// An equipped slot for the page's texts; `file`, `preset` and `author` are the records' values (None: absent).
#[derive(Clone, Debug, PartialEq)]
pub struct SlotInfo {
    pub list: &'static str,
    pub index: u8,
    pub preset_id: f64,
    pub file_id: f64,
    pub file: Option<Json>,
    pub preset: Option<Json>,
    pub author: Option<Json>,
    pub drawn: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub slots: Vec<SlotInfo>,
    /// The groups left out: records that didn't load, files a record lacks, files that didn't download or that the
    /// module couldn't read.
    pub errors: Vec<String>,
}

impl Outcome {
    /// The first drawn saber slot, left before right.
    pub fn first_saber(&self) -> Option<&SlotInfo> {
        ["leftSabers", "rightSabers"].iter().find_map(|l| self.slots.iter().find(|s| s.list == *l && s.drawn))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub ops: Vec<Op>,
    /// What the module has once `ops` are carried out.
    pub applied: Applied,
    /// None: the setup has no group (the module is stopped).
    pub outcome: Option<Outcome>,
}

/// Where [`plan`] leaves a call.
#[derive(Clone, Debug)]
pub enum Planned {
    /// Nothing to fetch: the host carries out the plan's calls.
    Done(Plan),
    /// Files to fetch first, then [`Pending::finish`].
    Fetch(Pending),
}

/// A group with its slot and its record's file.
#[derive(Clone, Debug)]
struct Slotted {
    list: &'static List,
    cat: &'static Category,
    index: u8,
    preset_id: f64,
    file_id: f64,
    file: Json,
    preset: Option<Json>,
    author: Option<Json>,
    settings: String,
    key: String,
}

/// A [`plan`] waiting for its files.
#[derive(Clone, Debug)]
pub struct Pending {
    /// The module starts over: the host loads it while it fetches the files; a load that fails ends the call with
    /// nothing changed.
    pub fresh: bool,
    /// The files to fetch: file id and viewer record entry (`link`, `name`).
    pub files: Vec<(f64, Json)>,
    state: Applied,
    /// The files left out, with their errors.
    failed: Vec<(f64, String)>,
    slotted: Vec<Slotted>,
    errors: Vec<String>,
}

/// Nothing equipped any more; `errors`: why (None: the setup has no group).
fn stopped(module: bool, errors: Option<Vec<String>>) -> Plan {
    Plan { ops: if module { vec![Op::Stop] } else { Vec::new() }, applied: Applied::default(), outcome: errors.map(|errors| Outcome { slots: Vec::new(), errors }) }
}

/// The calls that bring a player's module from `applied` to `setup` (ext.js loadSetup). `failed`: the module set stopped
/// (its status failed or unreadable), so it starts over. `records`: the viewer record ([`normalize_record`]) of each
/// preset in `setup.preset_ids()`, or why it didn't load. A group whose record or file is missing is left out with its
/// error; with no group left the module stops.
pub fn plan(applied: &Applied, failed: bool, setup: &Setup, records: &[(f64, Result<Json, String>)]) -> Planned {
    let groups: Vec<(&List, u8, &Group)> = LISTS.iter().zip(&setup.lists).flat_map(|(l, gs)| gs.iter().take(MAX_GROUPS).enumerate().map(move |(k, g)| (l, k as u8, g))).collect();
    if groups.is_empty() {
        return Planned::Done(stopped(applied.module, None));
    }
    let state = if applied.module && !failed { applied.clone() } else { Applied::default() };
    let mut errors = Vec::new();
    let mut found: Vec<(f64, &Json)> = Vec::new();
    let mut asked: Vec<f64> = Vec::new();
    for &(_, _, g) in &groups {
        if asked.contains(&g.preset_id) {
            continue;
        }
        asked.push(g.preset_id);
        match records.iter().find(|(k, _)| *k == g.preset_id) {
            Some((_, Ok(r))) => found.push((g.preset_id, r)),
            Some((_, Err(e))) => errors.push(e.clone()),
            None => {}
        }
    }
    let mut slotted: Vec<Slotted> = Vec::new();
    for &(list, index, g) in &groups {
        let Some(record) = found.iter().find(|(k, _)| *k == g.preset_id).map(|(_, r)| *r).filter(|r| r.truthy()) else { continue };
        let files = record.get("files").and_then(Json::as_array).unwrap_or(&[]);
        let Some(file) = files.iter().find(|f| f.get("id") == Some(&Json::Num(g.file_id))) else {
            errors.push(format!("preset {} has no file {}", js_number(g.preset_id), js_number(g.file_id)));
            continue;
        };
        let cat = list.category();
        slotted.push(Slotted {
            list,
            cat,
            index,
            preset_id: g.preset_id,
            file_id: g.file_id,
            file: file.clone(),
            preset: record.get("name").cloned(),
            author: record.get("author").cloned(),
            settings: g.settings_json(),
            key: format!("{}/{}/{}", cat.ext, list.hand, index),
        });
    }
    if slotted.is_empty() {
        return Planned::Done(stopped(state.module, Some(errors)));
    }
    let fresh = !state.module;
    let failed = if fresh { Vec::new() } else { state.unreadable.clone() };
    let mut files: Vec<(f64, Json)> = Vec::new();
    for s in slotted.iter().filter(|s| (fresh || !state.assets.contains(&s.file_id)) && !failed.iter().any(|(k, _)| *k == s.file_id)) {
        match files.iter_mut().find(|(id, _)| *id == s.file_id) {
            Some(n) => n.1 = s.file.clone(),
            None => files.push((s.file_id, s.file.clone())),
        }
    }
    Planned::Fetch(Pending { fresh, files, state, failed, slotted, errors })
}

impl Pending {
    /// The calls once the files are fetched, each carried out by `send` as it comes: `downloads[k]` is `files[k]`'s
    /// download (Err: why it failed); `send` gives back the Error log lines of the module's answer (to an
    /// [`Op::Asset`]: the module couldn't read the file), or Err when the call failed, which ends the call there. A group
    /// whose file failed is left out with its error; with no group left the module stops.
    pub fn finish(self, downloads: &[Result<(), String>], mut send: impl FnMut(&Op) -> Result<Vec<String>, String>) -> Result<Plan, String> {
        let Pending { fresh, files, mut state, mut failed, slotted, mut errors } = self;
        let mut ops = Vec::new();
        let mut run = |op: Op| {
            let answer = send(&op);
            ops.push(op);
            answer
        };
        if fresh {
            run(Op::Start)?;
            state = Applied { module: true, ..Applied::default() };
        }
        for ((file_id, file), download) in files.into_iter().zip(downloads) {
            if let Err(e) = download {
                failed.push((file_id, e.clone()));
                continue;
            }
            let lines = run(Op::Asset { file_id, file })?;
            if !lines.is_empty() {
                let e = lines.join("; ");
                failed.push((file_id, e.clone()));
                state.unreadable.push((file_id, e));
                continue;
            }
            if !state.assets.contains(&file_id) {
                state.assets.push(file_id);
            }
        }
        let failure = |id: f64| failed.iter().find(|(k, _)| *k == id).map(|(_, e)| e);
        let mut lost: Vec<String> = Vec::new();
        for e in slotted.iter().filter_map(|s| failure(s.file_id)) {
            if !lost.contains(e) {
                lost.push(e.clone());
            }
        }
        errors.extend(lost);
        let kept: Vec<&Slotted> = slotted.iter().filter(|s| failure(s.file_id).is_none()).collect();
        if kept.is_empty() {
            run(Op::Stop)?;
            return Ok(Plan { ops, applied: Applied::default(), outcome: Some(Outcome { slots: Vec::new(), errors }) });
        }
        let gone: Vec<AppliedSlot> = state.slots.iter().filter(|(key, _)| !kept.iter().any(|s| s.key == *key)).map(|(_, was)| was.clone()).collect();
        state.slots.retain(|(key, _)| kept.iter().any(|s| s.key == *key));
        for was in gone {
            run(Op::Unequip { category: was.category, hand: was.hand, index: was.index })?;
        }
        for s in &kept {
            let now = AppliedSlot { category: s.cat.ext, hand: s.list.hand, index: s.index, file_id: s.file_id, settings: s.settings.clone() };
            let (category, hand, index) = (now.category, now.hand, now.index);
            match state.slots.iter_mut().find(|(k, _)| *k == s.key) {
                Some((_, was)) => {
                    if was.file_id != s.file_id {
                        run(Op::Equip { category, hand, index, file_id: s.file_id, settings: s.settings.clone() })?;
                    } else if was.settings != s.settings {
                        run(Op::Settings { category, hand, index, settings: s.settings.clone() })?;
                    }
                    *was = now;
                }
                None => {
                    run(Op::Equip { category, hand, index, file_id: s.file_id, settings: s.settings.clone() })?;
                    state.slots.push((s.key.clone(), now));
                }
            }
        }
        let held: Vec<f64> = state.slots.iter().map(|(_, s)| s.file_id).collect();
        let dropped: Vec<f64> = state.assets.iter().copied().filter(|id| !held.contains(id)).collect();
        state.assets.retain(|id| held.contains(id));
        for file_id in dropped {
            run(Op::DropAsset { file_id })?;
        }
        let slots = kept
            .iter()
            .map(|s| SlotInfo { list: s.list.key, index: s.index, preset_id: s.preset_id, file_id: s.file_id, file: s.file.get("name").cloned(), preset: s.preset.clone(), author: s.author.clone(), drawn: s.cat.drawn })
            .collect();
        Ok(Plan { ops, applied: state, outcome: Some(Outcome { slots, errors }) })
    }
}
