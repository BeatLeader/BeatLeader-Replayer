//! Chroma's light events: ChromaLightSwitchEventEffect replaces LightSwitchEventEffect. Each light of the switch's id
//! has its own ChromaIDColorTween; an event refreshes the lights it selects (`lightID` through the LightIDTable, v2
//! `propID` through LightsPropagationGrouped, else all) with the type's LightColorizer color (`color`, v2 legacy
//! packed RGB, a `_lightGradient` ticked every frame, else the original colors). Boost toggles and gradient ticks re-run
//! every light's tween from its own previous event (soft refreshes). A fade's next same-type event is looked up per light
//! id (CustomDataDeserializer.NextSameTypeEvent).
//!
//! Seek-pure: per light group (lights selected by the same events) the color at a time is its previous event evaluated
//! with the colorizer color and boost state of its latest refresh.

use std::collections::{BTreeMap, HashMap};

use bsr_format::beatmap::{Beatmap, MapVersion};
use bsr_format::BpmTimeline;
use serde_json::Value;

use super::clock::{BoostTimeline, Clock};
use super::env::{boolv, f32v, Env};
use super::scheme::{color_of, mul, with_alpha, Color, ColorScheme, CLEAR};
use super::v2::{color_type, value_case, Case};
use crate::heck::points::{hsv_to_rgb, rgb_to_hsv};
use crate::heck::{bpm_at, Easing};

/// LegacyLightHelper.RGB_INT_OFFSET.
pub(crate) const RGB_INT_OFFSET: i32 = 2_000_000_000;

/// ChromaEventData.GradientObjectData with its duration in seconds.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Gradient {
    pub t0: f32,
    pub dur: f32,
    pub start: Color,
    pub end: Color,
    pub easing: Easing,
}

/// A basic event of the switch's type with its ChromaEventData.
#[derive(Clone, Debug)]
pub(crate) struct ChromaEv {
    pub t: f32,
    pub value: i32,
    pub fv: f32,
    pub ord: u32,
    /// The event's `color`, else (v2) the type's last legacy packed-RGB color at or before it.
    pub color: Option<Color>,
    pub gradient: Option<Gradient>,
    pub ids: Option<Vec<i32>>,
    pub prop_ids: Option<Vec<i32>>,
    pub easing: Option<Easing>,
    pub hsv: bool,
}

/// LegacyLightHelper.ColorFromInt.
pub(crate) fn legacy_color(value: i32) -> Color {
    let rgb = value - RGB_INT_OFFSET;
    [((rgb >> 16) & 0xff) as f32 / 255.0, ((rgb >> 8) & 0xff) as f32 / 255.0, (rgb & 0xff) as f32 / 255.0, 1.0]
}

fn id_list(v: &Value) -> Option<Vec<i32>> {
    match v {
        Value::Array(a) => Some(a.iter().filter_map(|x| x.as_f64().map(|f| f.round_ties_even() as i32)).collect()),
        Value::Number(n) => n.as_f64().map(|f| vec![f.round_ties_even() as i32]),
        _ => None,
    }
}

/// ChromaEventData's laser and ring fields (the rotation / ring chromafiers); absent keys are the defaults.
#[derive(Clone, Debug)]
pub(crate) struct EventData {
    /// `_lockPosition` / `lockRotation`.
    pub lock: bool,
    /// v2: `_speed` ?? `_preciseSpeed`.
    pub speed: Option<f32>,
    pub direction: Option<i32>,
    /// Lowercased (compared with the spawner's lowercased name).
    pub name_filter: Option<String>,
    pub rotation: Option<f32>,
    pub step: Option<f32>,
    pub prop: Option<f32>,
    /// v2 only.
    pub counter_spin: bool,
    pub reset: bool,
    pub step_mult: f32,
    pub prop_mult: f32,
    pub speed_mult: f32,
}

impl Default for EventData {
    fn default() -> EventData {
        EventData {
            lock: false,
            speed: None,
            direction: None,
            name_filter: None,
            rotation: None,
            step: None,
            prop: None,
            counter_spin: false,
            reset: false,
            step_mult: 1.0,
            prop_mult: 1.0,
            speed_mult: 1.0,
        }
    }
}

fn event_data(cd: &Value, v2: bool) -> Option<EventData> {
    if !cd.is_object() {
        return None;
    }
    let k = |a: &str, b: &str| -> &Value { &cd[if v2 { a } else { b }] };
    let f = |v: &Value| v.as_f64().map(|x| x as f32);
    let speed = f(k("_speed", "speed")).or_else(|| if v2 { f(&cd["_preciseSpeed"]) } else { None });
    let mult = |key: &str| if v2 { f(&cd[key]).unwrap_or(1.0) } else { 1.0 };
    Some(EventData {
        lock: k("_lockPosition", "lockRotation").as_bool().unwrap_or(false),
        speed,
        // CustomData.Get<int?>: Convert.ToInt32 (round half to even)
        direction: k("_direction", "direction").as_f64().map(|x| x.round_ties_even() as i32),
        name_filter: k("_nameFilter", "nameFilter").as_str().map(str::to_lowercase),
        rotation: f(k("_rotation", "rotation")),
        step: f(k("_step", "step")),
        prop: f(k("_prop", "prop")),
        counter_spin: v2 && cd["_counterSpin"].as_bool() == Some(true),
        reset: v2 && cd["_reset"].as_bool() == Some(true),
        step_mult: mult("_stepMult"),
        prop_mult: mult("_propMult"),
        speed_mult: mult("_speedMult"),
    })
}

/// Per basic event (by callback order `ord`), its laser / ring ChromaEventData fields.
pub(crate) type EventDataMap = HashMap<u32, EventData>;

/// The events of every type with their Chroma data, per type in callback order (equal times in file order; `ord` =
/// the index among every basic event), parsed in steps.
pub(crate) struct ChromaEvents {
    v2: bool,
    /// (song time, basic event index), time-sorted.
    idx: Vec<(f32, usize)>,
    /// LegacyLightHelper (v2): per type, the packed-RGB events' colors.
    legacy: HashMap<i32, Vec<(f32, Color)>>,
    out: HashMap<i32, Vec<ChromaEv>>,
    data: EventDataMap,
    next: usize,
}

impl ChromaEvents {
    pub fn new(map: &Beatmap, timeline: &BpmTimeline) -> ChromaEvents {
        let v2 = map.version == MapVersion::V2;
        let mut idx: Vec<(f32, usize)> = map.basic_events.iter().enumerate().map(|(i, e)| (timeline.beat_to_time(e.beat), i)).collect();
        idx.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut legacy: HashMap<i32, Vec<(f32, Color)>> = Default::default();
        if v2 {
            for &(t, i) in &idx {
                let e = &map.basic_events[i];
                if e.value >= RGB_INT_OFFSET {
                    legacy.entry(e.event_type).or_default().push((t, legacy_color(e.value)));
                }
            }
        }
        ChromaEvents { v2, idx, legacy, out: Default::default(), data: EventDataMap::default(), next: 0 }
    }

    /// Parses events while `more()` says so (at least one); true once every event is in.
    pub fn step(&mut self, map: &Beatmap, timeline: &BpmTimeline, more: &mut dyn FnMut() -> bool) -> bool {
        let v2 = self.v2;
        while self.next < self.idx.len() {
            let ord = self.next;
            let (t, i) = self.idx[ord];
            self.next += 1;
            let e = &map.basic_events[i];
            let cd: Value = e.custom_data.as_deref().and_then(|r| serde_json::from_str(r.get()).ok()).unwrap_or(Value::Null);
            let k = |s: &str| -> String { if v2 { format!("_{s}") } else { s.to_owned() } };
            let mut color = color_of(&cd[k("color").as_str()]).filter(|_| cd[k("color").as_str()].as_array().is_some_and(|a| a.len() >= 3));
            if color.is_none() {
                if let Some(list) = self.legacy.get(&e.event_type) {
                    let n = list.partition_point(|x| x.0 <= t);
                    color = n.checked_sub(1).map(|j| list[j].1);
                }
            }
            let gradient = if v2 && cd["_lightGradient"].is_object() {
                let g = &cd["_lightGradient"];
                let beats = f32v(&g["_duration"], 0.0);
                Some(Gradient {
                    t0: t,
                    // ChromaGradientController.AddGradient: 60 · duration / currentBpm
                    dur: (60.0 * beats as f64 / bpm_at(timeline, e.beat) as f64) as f32,
                    start: color_of(&g["_startColor"]).unwrap_or([1.0; 4]),
                    end: color_of(&g["_endColor"]).unwrap_or([1.0; 4]),
                    easing: g["_easing"].as_str().and_then(Easing::parse).unwrap_or(Easing::Linear),
                })
            } else {
                None
            };
            if let Some(d) = event_data(&cd, v2) {
                self.data.insert(ord as u32, d);
            }
            self.out.entry(e.event_type).or_default().push(ChromaEv {
                t,
                value: e.value,
                fv: e.float_value,
                ord: ord as u32,
                color,
                gradient,
                ids: id_list(&cd[k("lightID").as_str()]),
                // propID is v2-only (and deprecated)
                prop_ids: if v2 { id_list(&cd["_propID"]) } else { None },
                easing: cd[k("easing").as_str()].as_str().and_then(Easing::parse),
                hsv: cd[k("lerpType").as_str()].as_str() == Some("HSV"),
            });
            if self.next % 64 == 0 && !more() {
                break;
            }
        }
        self.next >= self.idx.len()
    }

    pub fn finish(self) -> (HashMap<i32, Vec<ChromaEv>>, EventDataMap) {
        (self.out, self.data)
    }
}

/// The switch's colors: `orig` = LightColorizer._originalColors (_lightColor0 / 1 / 0Boost / 1Boost's base colors),
/// `mult` / `hmult` = the _lightColor* / _highlightColor* multipliers, `light` = the base game's _lightColor*.color,
/// `w` / `w_boost` = ColorManager ColorW.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Palette {
    orig: [Color; 4],
    mult: [Color; 4],
    hmult: [Color; 4],
    light: [Color; 4],
    w: Color,
    w_boost: Color,
}

impl Palette {
    pub fn new(env: &Env, sw: &Value, scheme: &ColorScheme) -> Option<Palette> {
        let c = &sw["colors"];
        let assets = &env.lighting["environmentColorAssets"];
        let src = |k: &str| -> Option<Color> {
            let e = &c[k];
            match e["source"].as_str().and_then(|s| assets[s].as_str()) {
                Some(slot) => scheme.slot(slot),
                None => color_of(&e["sourceColor"]),
            }
        };
        let m = |k: &str| color_of(&c[k]["multiplier"]).unwrap_or([1.0; 4]);
        let names = ["lightColor0", "lightColor1", "lightColor0Boost", "lightColor1Boost"];
        let hnames = ["highlightColor0", "highlightColor1", "highlightColor0Boost", "highlightColor1Boost"];
        let mut orig = [CLEAR; 4];
        let mut mult = [CLEAR; 4];
        let mut hmult = [CLEAR; 4];
        let mut light = [CLEAR; 4];
        for i in 0..4 {
            orig[i] = src(names[i])?;
            mult[i] = m(names[i]);
            hmult[i] = m(hnames[i]);
            light[i] = mul(orig[i], mult[i]);
        }
        Some(Palette { orig, mult, hmult, light, w: scheme.color_w, w_boost: if scheme.supports_boost { scheme.color_w_boost } else { scheme.color_w } })
    }

    /// ChromaLightSwitchEventEffect.GetNormalColor: ColorW, else the colorizer color (`c`, or the original) × the
    /// _lightColor multiplier.
    fn normal(&self, v: i32, c: Option<Color>, boost: bool) -> Color {
        self.scaled(v, c, boost, &self.mult)
    }

    /// GetHighlightColor: the same with the _highlightColor multiplier.
    fn highlight(&self, v: i32, c: Option<Color>, boost: bool) -> Color {
        self.scaled(v, c, boost, &self.hmult)
    }

    fn scaled(&self, v: i32, c: Option<Color>, boost: bool, mult: &[Color; 4]) -> Color {
        let t = color_type(v);
        if t == 2 {
            return if boost { self.w_boost } else { self.w };
        }
        let i = t + if boost { 2 } else { 0 };
        mul(c.unwrap_or(self.orig[i]), mult[i])
    }

    /// The base game's GetNormalColor: the fade-to-next target without a Chroma color of its own.
    fn base_normal(&self, v: i32, boost: bool) -> Color {
        let t = color_type(v);
        if t == 2 {
            return if boost { self.w_boost } else { self.w };
        }
        self.light[t + if boost { 2 } else { 0 }]
    }
}

#[derive(Clone, Copy, Debug)]
enum SegKind {
    Null,
    Color(Color),
    Grad(Gradient),
}

/// The colorizer state set by event `i` at `t`.
#[derive(Clone, Copy, Debug)]
struct Seg {
    i: u32,
    t: f32,
    kind: SegKind,
}

/// A gradient's tick interval [a, b]; b is its end, or the cancelling event's time when `cut`.
#[derive(Clone, Copy, Debug)]
struct Span {
    a: f32,
    b: f32,
    grad: Gradient,
    cut: bool,
}

/// Lights selected by the same events: `sel` = indices of the refreshing events, `next[j]` = the list index of
/// sel[j]'s next same-type event for this tween Id (or -1), `reach` = from when soft refreshes reach the group
/// (Refresh(false) returns at the first registered tween without a previous event).
#[derive(Clone, Debug)]
pub(crate) struct Group {
    sel: Vec<u32>,
    next: Vec<i32>,
    reach: f32,
    late: bool,
    /// Positions in the id's light list.
    pub units: Vec<u32>,
}

pub(crate) struct ChromaSwitch {
    pub lights_id: i32,
    pal: Palette,
    off: f32,
    light_on_start: bool,
    list: Vec<ChromaEv>,
    segs: Vec<Seg>,
    spans: Vec<Span>,
    toggles: Vec<f32>,
    /// Untargeted map: one group for every light; `late_units` = units registered after the switch's Start
    /// (Color.clear before the first event).
    pub single: Option<Group>,
    pub late_units: Vec<u32>,
    /// Targeted map: the groups, and the broadcast-only group (the id's own color).
    pub groups: Vec<Group>,
    pub aux: Option<Group>,
}

/// A sampled color, the last ColorWasSet time, the event's callback order when that set was the event's own, and
/// whether no event has refreshed it yet.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sample {
    pub color: Color,
    pub changed_at: f32,
    pub changed_ord: u32,
    pub pre_event: bool,
}

/// ChromaIDColorTween.GetValue's mix: LerpUnclamped in RGB, or HSV (per-channel unclamped lerp, Color.HSVToRGB
/// without a hue wrap); alpha linear.
fn lerp_color(a: Color, b: Color, k: f32, hsv: bool) -> Color {
    let l = |x: f32, y: f32| x + (y - x) * k;
    if hsv {
        let ha = rgb_to_hsv(a[0], a[1], a[2]);
        let hb = rgb_to_hsv(b[0], b[1], b[2]);
        let rgb = hsv_to_rgb(l(ha[0], hb[0]), l(ha[1], hb[1]), l(ha[2], hb[2]));
        [rgb[0], rgb[1], rgb[2], l(a[3], b[3])]
    } else {
        [l(a[0], b[0]), l(a[1], b[1]), l(a[2], b[2]), l(a[3], b[3])]
    }
}

/// ChromaGradientEvent.Interpolate: start before, LerpUnclamped(start, end, ease(elapsed / duration)) within, end after.
fn grad_color(g: &Gradient, t: f32) -> Color {
    let el = t - g.t0;
    if el < 0.0 {
        return g.start;
    }
    if g.dur <= 0.0 || el > g.dur {
        return g.end;
    }
    lerp_color(g.start, g.end, g.easing.apply(el / g.dur), false)
}

impl ChromaSwitch {
    /// `units` = the id's registered lights in registration order: (component PathID, propagation key; None without a
    /// transform of its own); `table` = the id's LightIDTable (Chroma id -> index) after the registrations.
    #[allow(clippy::too_many_arguments)]
    pub fn new(sw: &Value, pal: Palette, list: Vec<ChromaEv>, boost: &BoostTimeline, clock: &Clock, units: &[(Option<i64>, Option<i64>)], table: Option<&BTreeMap<i64, i64>>) -> ChromaSwitch {
        let lights_id = sw["lightsId"].as_i64().unwrap_or(-1) as i32;
        let off = f32v(&sw["offColorIntensity"], 0.0);
        let light_on_start = boolv(&sw["lightOnStart"], false);
        // The colorizer timeline: a gradient starts (cancelling a running one); an explicit color colorizes and cancels
        // the gradient; neither resets to the original colors unless a gradient is still active at the callback.
        let mut segs = Vec::new();
        let mut spans: Vec<Span> = Vec::new();
        let mut kind_null = true;
        let mut grad: Option<Gradient> = None;
        let mut span: Option<usize> = None;
        for (i, e) in list.iter().enumerate() {
            // ChromaGradientController.Tick (Update) interpolates at the previous frame's song time, so a gradient still
            // runs in the frame that delivers an event at or past its end while the previous frame was not past it:
            // that event cuts it before its final tick.
            let cancel = |t: f32, spans: &mut Vec<Span>, span: &mut Option<usize>, grad: &mut Option<Gradient>| {
                if let Some(s) = *span {
                    if t < spans[s].b || clock.frame_before(t) <= spans[s].b {
                        spans[s].b = t;
                        spans[s].cut = true;
                    }
                }
                *span = None;
                *grad = None;
            };
            if let Some(g) = e.gradient {
                cancel(e.t, &mut spans, &mut span, &mut grad);
                grad = Some(g);
                if g.dur > 0.0 && e.color.is_none() {
                    spans.push(Span { a: e.t, b: e.t + g.dur, grad: g, cut: false });
                    span = Some(spans.len() - 1);
                }
            }
            if let Some(c) = e.color {
                cancel(e.t, &mut spans, &mut span, &mut grad);
                segs.push(Seg { i: i as u32, t: e.t, kind: SegKind::Color(c) });
                kind_null = false;
            } else if let Some(g) = e.gradient {
                segs.push(Seg { i: i as u32, t: e.t, kind: SegKind::Grad(g) });
                kind_null = false;
            } else {
                // IsGradientActive: Tick drops a gradient once the previous frame's song time is past its end
                let active = grad.is_some_and(|g| clock.frame_before(e.t) - g.t0 <= g.dur + 1e-6);
                if !active {
                    grad = None;
                    span = None;
                    if !kind_null {
                        segs.push(Seg { i: i as u32, t: e.t, kind: SegKind::Null });
                        kind_null = true;
                    }
                }
            }
        }
        let toggles = boost.toggles.clone();
        let n = units.len() as u32;
        let targeted = list.iter().any(|e| e.ids.is_some() || e.prop_ids.is_some());
        let sw_reg = sw["reg"].as_i64();
        // a light registered after the switch's Start gets Color.clear: scene lights Start in descending PathID; ring
        // clones, duplicates and later lights have no PathID
        let late: Vec<bool> = units.iter().map(|(reg, _)| sw_reg.is_some_and(|s| !reg.is_some_and(|r| r > s))).collect();
        // the next event of a light's chain after event i: the first later event without lightIDs or naming the chain id
        let unnamed: Vec<u32> = (0..list.len() as u32).filter(|&i| list[i as usize].ids.is_none()).collect();
        let mut naming: HashMap<i32, Vec<u32>> = HashMap::new();
        for (i, e) in list.iter().enumerate() {
            for &id in e.ids.iter().flatten() {
                let v = naming.entry(id).or_default();
                if v.last() != Some(&(i as u32)) {
                    v.push(i as u32);
                }
            }
        }
        let make_group = |sel: Vec<u32>, chain_id: i32, reach: f32, late: bool| -> Group {
            let named = naming.get(&chain_id).map_or(&[][..], |v| v.as_slice());
            let after = |v: &[u32], i: u32| v.get(v.partition_point(|&j| j <= i)).copied();
            let next = sel
                .iter()
                .map(|&s| match (after(&unnamed, s), after(named, s)) {
                    (Some(a), Some(b)) => a.min(b) as i32,
                    (a, b) => a.or(b).map_or(-1, |x| x as i32),
                })
                .collect();
            Group { sel, next, reach, late, units: Vec::new() }
        };
        let mut out = ChromaSwitch {
            lights_id,
            pal,
            off,
            light_on_start,
            list: Vec::new(),
            segs,
            spans,
            toggles,
            single: None,
            late_units: Vec::new(),
            groups: Vec::new(),
            aux: None,
        };
        if !targeted {
            let all: Vec<u32> = (0..list.len() as u32).collect();
            let reach = list.first().map_or(f32::INFINITY, |e| e.t);
            let mut g = make_group(all, 0, reach, false);
            g.units = (0..n).collect();
            out.single = Some(g);
            out.late_units = (0..n).filter(|&u| late[u as usize]).collect();
            out.list = list;
            return out;
        }
        // per event: None = every light, else the selected positions (propID first, else lightID through the table: an
        // id the table lacks is the index itself)
        let mut prop_groups: Option<Vec<Vec<u32>>> = None;
        let selected: Vec<Option<Vec<u32>>> = list
            .iter()
            .map(|e| {
                if let Some(p) = &e.prop_ids {
                    let groups = prop_groups.get_or_insert_with(|| propagation_groups(units));
                    let mut set: Vec<u32> = p.iter().filter_map(|&k| groups.get(k.max(0) as usize).filter(|_| k >= 0)).flatten().copied().collect();
                    set.sort_unstable();
                    set.dedup();
                    Some(set)
                } else {
                    e.ids.as_ref().map(|ids| {
                        let mut set: Vec<u32> = ids
                            .iter()
                            .map(|&id| table.and_then(|t| t.get(&(id as i64)).copied()).unwrap_or(id as i64))
                            .filter(|&m| m >= 0 && (m as u32) < n)
                            .map(|m| m as u32)
                            .collect();
                        set.sort_unstable();
                        set.dedup();
                        set
                    })
                }
            })
            .collect();
        // a light's tween Id: GetActiveTableValueReverse ?? 0
        let mut reverse_of: HashMap<i64, i64> = HashMap::new();
        for (&k, &v) in table.into_iter().flatten() {
            reverse_of.entry(v).or_insert(k);
        }
        let reverse = |u: u32| -> i32 { reverse_of.get(&(u as i64)).map_or(0, |&k| k as i32) };
        // per unit, the events selecting it by id in list order
        let mut targeting: Vec<Vec<u32>> = vec![Vec::new(); n as usize];
        for (i, s) in selected.iter().enumerate() {
            for &u in s.iter().flatten() {
                targeting[u as usize].push(i as u32);
            }
        }
        let broadcast: Vec<u32> = (0..list.len() as u32).filter(|&i| selected[i as usize].is_none()).collect();
        // (targeting events, chain, reach, late) -> the group of the units sharing them, in first-seen order
        let mut groups: Vec<Group> = Vec::new();
        let mut group_of: HashMap<(Vec<u32>, i32, u32, bool), usize> = HashMap::new();
        let mut reach = f32::NEG_INFINITY;
        for u in 0..n {
            let targeted_sel = std::mem::take(&mut targeting[u as usize]);
            let first_i = match (broadcast.first(), targeted_sel.first()) {
                (Some(&a), Some(&b)) => Some(a.min(b)),
                (a, b) => a.or(b).copied(),
            };
            let first = first_i.map_or(f32::INFINITY, |i| list[i as usize].t);
            if first > reach {
                reach = first;
            }
            let chain = reverse(u);
            let is_late = late[u as usize];
            let key = (targeted_sel, chain, reach.to_bits(), is_late);
            match group_of.get(&key) {
                Some(&g) => groups[g].units.push(u),
                None => {
                    let mut sel: Vec<u32> = broadcast.iter().chain(key.0.iter()).copied().collect();
                    sel.sort_unstable();
                    let mut g = make_group(sel, chain, reach, is_late);
                    g.units.push(u);
                    group_of.insert(key, groups.len());
                    groups.push(g);
                }
            }
        }
        out.groups = groups;
        let reach = broadcast.first().map_or(f32::INFINITY, |&i| list[i as usize].t);
        out.aux = Some(make_group(broadcast, 0, reach, false));
        out.list = list;
        out
    }

    /// The latest soft refresh reaching `gr` in (t_e, upper]: a boost change or a gradient tick (every frame while the
    /// type's gradient runs, the last at its end). Returns (time, the gradient span when it is that tick's).
    fn soft_refresh(&self, gr: &Group, t_e: f32, upper: f32) -> (f32, Option<Span>) {
        let mut best = f32::NEG_INFINITY;
        let mut span = None;
        let ti = self.toggles.partition_point(|&x| x <= upper);
        if let Some(&t) = ti.checked_sub(1).map(|i| &self.toggles[i]) {
            if t > t_e && t >= gr.reach {
                best = t;
            }
        }
        let mut gi = self.spans.partition_point(|s| s.a <= upper) as isize - 1;
        if gi >= 0 && self.spans[gi as usize].a == upper {
            // ticks run strictly after the gradient's own event
            gi -= 1;
        }
        if gi >= 0 {
            let s = self.spans[gi as usize];
            let t = upper.min(s.b);
            if t > t_e && t >= gr.reach && t > best {
                best = t;
                span = Some(s);
            }
        }
        (best, span)
    }

    /// The colorizer color after list event `ei`'s own refresh, at `t`.
    fn colorizer_after(&self, ei: u32, t: f32) -> Option<Color> {
        let n = self.segs.partition_point(|s| s.i <= ei);
        self.seg_color(n.checked_sub(1), t)
    }

    /// The colorizer color at `t` (every event at or before `t` processed).
    fn colorizer_at(&self, t: f32) -> Option<Color> {
        let n = self.segs.partition_point(|s| s.t <= t);
        self.seg_color(n.checked_sub(1), t)
    }

    fn seg_color(&self, si: Option<usize>, t: f32) -> Option<Color> {
        match self.segs.get(si?)?.kind {
            SegKind::Null => None,
            SegKind::Color(c) => Some(c),
            SegKind::Grad(g) => Some(grad_color(&g, t)),
        }
    }

    /// A light group's color at `now`.
    pub fn group_color(&self, gr: &Group, now: f32, boost: &BoostTimeline, clock: &Clock) -> Sample {
        let list = &self.list;
        let mut j = gr.sel.partition_point(|&i| list[i as usize].t <= now) as isize - 1;
        // a value outside Refresh's cases changes nothing (a running tween goes on) and, as the light's previous event,
        // makes every later soft refresh a no-op
        let mut cap = f32::INFINITY;
        while j >= 0 && value_case(list[gr.sel[j as usize] as usize].value) == Case::None {
            cap = list[gr.sel[j as usize] as usize].t;
            j -= 1;
        }
        if j < 0 {
            // RegisterLight: GetNormalColor(0) at the off intensity (unless _lightOnStart); a late light: Color.clear
            let color = if gr.late {
                CLEAR
            } else {
                let c = self.pal.normal(0, None, false);
                if self.light_on_start {
                    c
                } else {
                    with_alpha(c, self.off)
                }
            };
            return Sample { color, changed_at: f32::NEG_INFINITY, changed_ord: u32::MAX, pre_event: true };
        }
        let j = j as usize;
        let ei = gr.sel[j];
        let e = &list[ei as usize];
        let (soft, span) = self.soft_refresh(gr, e.t, if now < cap { now } else { cap });
        let (c, boost_on) = if soft > e.t {
            // a gradient's last tick before the event that cancels it interpolates at the previous frame's song time
            let c = match span {
                Some(s) if s.cut && soft == s.b => Some(grad_color(&s.grad, clock.frame_before(soft))),
                _ => self.colorizer_at(soft),
            };
            (c, boost.active_at(soft))
        } else {
            (self.colorizer_after(ei, e.t), boost.active_at(e.t))
        };
        let next = gr.next[j];
        let (color, tween_end) = self.event_color(e, (next >= 0).then(|| &list[next as usize]), c, boost_on, now, clock);
        let changed_at = if now < tween_end { now } else if tween_end > soft { tween_end } else { soft };
        let changed_ord = if changed_at == e.t { e.ord } else { u32::MAX };
        Sample { color, changed_at, changed_ord, pre_event: false }
    }

    /// Refresh's value switch + CheckNextEventForFadeBetter for event `e` (next same-type event `next`) with colorizer
    /// color `c`. Returns the color and the end of its tween.
    fn event_color(&self, e: &ChromaEv, next: Option<&ChromaEv>, c: Option<Color>, boost: bool, now: f32, clock: &Clock) -> (Color, f32) {
        let (v, fv) = (e.value, e.fv);
        let kase = value_case(v);
        if kase == Case::Flash || kase == Case::Fade {
            // highlight -> normal (flash 0.6 s easeOutCubic) / -> normal at the off alpha (fade 1.5 s easeOutExpo),
            // restarted at the delivery frame
            let mut from = self.pal.highlight(v, c, boost);
            from[3] *= fv;
            let mut to = self.pal.normal(v, c, boost);
            to[3] = if kase == Case::Flash { to[3] * fv } else { self.off * fv };
            let dur = if kase == Case::Flash { 0.6 } else { 1.5 };
            let t0 = clock.delivery_time(e.t);
            let ease = e.easing.unwrap_or(if kase == Case::Flash { Easing::OutCubic } else { Easing::OutExpo });
            let k = ease.apply(((now - t0) / dur).clamp(0.0, 1.0));
            return (lerp_color(from, to, k, e.hsv), t0 + dur);
        }
        // Chroma's OFF always takes color0, at _offColorIntensity · floatValue
        let mut out = self.pal.normal(if kase == Case::Off { 0 } else { v }, c, boost);
        out[3] = if kase == Case::Off { self.off * fv } else { out[3] * fv };
        let Some(n) = next.filter(|n| matches!(n.value, 4 | 8 | 12)) else { return (out, e.t) };
        // fade to the next event: its own color × the light multiplier, else the base game's normal color
        let nt = color_type(n.value);
        let mut to = match (nt != 2, n.color) {
            (true, Some(col)) => mul(col, self.pal.mult[nt + if boost { 2 } else { 0 }]),
            _ => self.pal.base_normal(n.value, boost),
        };
        to[3] *= n.fv;
        let from = if kase == Case::Off { with_alpha(to, 0.0) } else { out };
        let seg = n.t - e.t;
        let k = e.easing.unwrap_or(Easing::Linear).apply(if seg > 0.0 { ((now - e.t) / seg).clamp(0.0, 1.0) } else { 1.0 });
        (lerp_color(from, to, k, e.hsv), n.t)
    }
}

/// LightColorizer.LightsPropagationGrouped: units grouped by their propagation key, in first-seen order.
fn propagation_groups(units: &[(Option<i64>, Option<i64>)]) -> Vec<Vec<u32>> {
    let mut keys: Vec<i64> = Vec::new();
    let mut groups: Vec<Vec<u32>> = Vec::new();
    for (u, &(_, key)) in units.iter().enumerate() {
        let Some(key) = key else { continue };
        match keys.iter().position(|&k| k == key) {
            Some(g) => groups[g].push(u as u32),
            None => {
                keys.push(key);
                groups.push(vec![u as u32]);
            }
        }
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(t: f32, value: i32) -> ChromaEv {
        ChromaEv { t, value, fv: 1.0, ord: 0, color: None, gradient: None, ids: None, prop_ids: None, easing: None, hsv: false }
    }

    fn pal() -> Palette {
        let red = [1.0, 0.0, 0.0, 1.0];
        let blue = [0.0, 0.0, 1.0, 1.0];
        let m = [1.0, 1.0, 1.0, 0.75];
        Palette { orig: [red, blue, red, blue], mult: [m; 4], hmult: [[1.0; 4]; 4], light: [mul(red, m), mul(blue, m), mul(red, m), mul(blue, m)], w: [1.0; 4], w_boost: [1.0; 4] }
    }

    #[test]
    fn colors_ids_and_gradients() {
        let sw = serde_json::json!({"lightsId": 1, "offColorIntensity": 0.0});
        let mut a = ev(1.0, 1);
        a.color = Some([0.0, 1.0, 0.0, 1.0]);
        a.ids = Some(vec![2]);
        let mut b = ev(2.0, 5);
        b.ids = Some(vec![1]);
        let mut g = ev(3.0, 1);
        g.gradient = Some(Gradient { t0: 3.0, dur: 2.0, start: [1.0, 1.0, 1.0, 1.0], end: [0.0, 0.0, 0.0, 1.0], easing: Easing::Linear });
        let clock = Clock::default();
        let boost = BoostTimeline::default();
        let units = [(None, Some(0i64)), (None, Some(1))];
        let s = ChromaSwitch::new(&sw, pal(), vec![a, b, g], &boost, &clock, &units, None);
        // without a table ids map 1:1 (lightID 2 is out of range: dropped)
        let g1 = s.groups.iter().find(|g| g.units.contains(&1)).unwrap();
        let g0 = s.groups.iter().find(|g| g.units.contains(&0)).unwrap();
        // before any event: Color0 at the off intensity
        assert_eq!(s.group_color(g0, 0.5, &boost, &clock).color, [1.0, 0.0, 0.0, 0.0]);
        // unit 1 on Color1 at 2.5 (the colorizer was reset to the original by the colorless event)
        let c = s.group_color(g1, 2.5, &boost, &clock).color;
        assert_eq!(c, [0.0, 0.0, 1.0, 0.75]);
        // the broadcast gradient event refreshes both; at 4 s half way white -> black, × the multiplier
        let c = s.group_color(g0, 4.0, &boost, &clock).color;
        assert!((c[0] - 0.5).abs() < 1e-5 && (c[3] - 0.75).abs() < 1e-6, "{c:?}");
    }

    #[test]
    fn color_event_at_a_gradient_end_cuts_it() {
        // a broadcast gradient 0 -> 2 s, then a targeted color event exactly at its end: the untargeted light holds the
        // gradient at the previous frame (1.5 s), not its end color
        let sw = serde_json::json!({"lightsId": 1, "offColorIntensity": 0.0});
        let mut g = ev(0.0, 1);
        g.gradient = Some(Gradient { t0: 0.0, dur: 2.0, start: [1.0, 1.0, 1.0, 1.0], end: [0.0, 0.0, 0.0, 0.0], easing: Easing::Linear });
        let mut c = ev(2.0, 1);
        c.color = Some([0.0, 1.0, 0.0, 1.0]);
        c.ids = Some(vec![1]);
        let clock = Clock::new(vec![0.0, 0.5, 1.0, 1.5, 2.0, 2.5, 3.0]);
        let boost = BoostTimeline::default();
        let units = [(None, Some(0i64)), (None, Some(1))];
        let s = ChromaSwitch::new(&sw, pal(), vec![g, c], &boost, &clock, &units, None);
        let g0 = s.groups.iter().find(|g| g.units.contains(&0)).unwrap();
        let col = s.group_color(g0, 2.6, &boost, &clock).color;
        assert!((col[0] - 0.25).abs() < 1e-5 && (col[1] - 0.25).abs() < 1e-5 && (col[3] - 0.25 * 0.75).abs() < 1e-5, "{col:?}");
    }
}
