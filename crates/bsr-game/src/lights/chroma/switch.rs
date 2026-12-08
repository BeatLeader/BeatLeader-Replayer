use super::super::clock::{BoostTimeline, Clock};
use super::super::env::{boolv, f32v};
use super::super::scheme::{mul, with_alpha, Color, CLEAR};
use super::super::v2::{color_type, value_case, Case};
use super::{ChromaEv, Gradient, Palette};
use crate::heck::points::{hsv_to_rgb, rgb_to_hsv};
use crate::heck::Easing;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

#[derive(Clone, Copy, Debug)]
pub(super) enum SegKind {
    Null,
    Color(Color),
    Grad(Gradient),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Seg {
    pub(super) i: u32,
    pub(super) t: f32,
    pub(super) kind: SegKind,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Span {
    pub(super) a: f32,
    pub(super) b: f32,
    pub(super) grad: Gradient,
    pub(super) cut: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Group {
    pub(super) sel: Vec<u32>,
    pub(super) next: Vec<i32>,
    pub(super) reach: f32,
    pub(super) late: bool,
    pub units: Vec<u32>,
}

pub(crate) struct ChromaSwitch {
    pub lights_id: i32,
    pub(super) palette: Palette,
    pub(super) off: f32,
    pub(super) light_on_start: bool,
    pub(super) list: Vec<ChromaEv>,
    pub(super) segs: Vec<Seg>,
    pub(super) spans: Vec<Span>,
    pub(super) toggles: Vec<f32>,
    /// Untargeted map: one group for every light; `late_units`
    pub single: Option<Group>,
    pub late_units: Vec<u32>,
    pub groups: Vec<Group>,
    pub aux: Option<Group>,
}

/// A sampled color, the last ColorWasSet time
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sample {
    pub color: Color,
    pub changed_at: f32,
    pub changed_ord: u32,
    pub pre_event: bool,
}

/// ChromaIDColorTween.GetValue's mix: LerpUnclamped in RGB, or HSV
pub(super) fn lerp_color(a: Color, b: Color, k: f32, hsv: bool) -> Color {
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

/// ChromaGradientEvent.Interpolate: start before
pub(super) fn grad_color(g: &Gradient, t: f32) -> Color {
    let el = t - g.start_time;
    if el < 0.0 {
        return g.start;
    }
    if g.duration <= 0.0 || el > g.duration {
        return g.end;
    }
    lerp_color(g.start, g.end, g.easing.apply(el / g.duration), false)
}

impl ChromaSwitch {
    /// `units` = the id's registered lights in registration order
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        switch_tag: &Value,
        palette: Palette,
        list: Vec<ChromaEv>,
        boost: &BoostTimeline,
        clock: &Clock,
        units: &[(Option<i64>, Option<i64>)],
        table: Option<&BTreeMap<i64, i64>>,
    ) -> ChromaSwitch {
        let lights_id = switch_tag["lightsId"].as_i64().unwrap_or(-1) as i32;
        let off = f32v(&switch_tag["offColorIntensity"], 0.0);
        let light_on_start = boolv(&switch_tag["lightOnStart"], false);
        let mut segs = Vec::new();
        let mut spans: Vec<Span> = Vec::new();
        let mut kind_null = true;
        let mut grad: Option<Gradient> = None;
        let mut span: Option<usize> = None;
        for (i, e) in list.iter().enumerate() {
            // ChromaGradientController.Tick interpolates at the previous frame's song time
            let cancel = |t: f32,
                          spans: &mut Vec<Span>,
                          span: &mut Option<usize>,
                          grad: &mut Option<Gradient>| {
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
                if g.duration > 0.0 && e.color.is_none() {
                    spans.push(Span {
                        a: e.t,
                        b: e.t + g.duration,
                        grad: g,
                        cut: false,
                    });
                    span = Some(spans.len() - 1);
                }
            }
            if let Some(c) = e.color {
                cancel(e.t, &mut spans, &mut span, &mut grad);
                segs.push(Seg {
                    i: i as u32,
                    t: e.t,
                    kind: SegKind::Color(c),
                });
                kind_null = false;
            } else if let Some(g) = e.gradient {
                segs.push(Seg {
                    i: i as u32,
                    t: e.t,
                    kind: SegKind::Grad(g),
                });
                kind_null = false;
            } else {
                let active = grad
                    .is_some_and(|g| clock.frame_before(e.t) - g.start_time <= g.duration + 1e-6);
                if !active {
                    grad = None;
                    span = None;
                    if !kind_null {
                        segs.push(Seg {
                            i: i as u32,
                            t: e.t,
                            kind: SegKind::Null,
                        });
                        kind_null = true;
                    }
                }
            }
        }
        let toggles = boost.toggles.clone();
        let n = units.len() as u32;
        let targeted = list.iter().any(|e| e.ids.is_some() || e.prop_ids.is_some());
        let sw_reg = switch_tag["reg"].as_i64();
        // a light registered after the switch's Start gets Color.clear
        let late: Vec<bool> = units
            .iter()
            .map(|(reg, _)| sw_reg.is_some_and(|s| !reg.is_some_and(|r| r > s)))
            .collect();
        let unnamed: Vec<u32> = (0..list.len() as u32)
            .filter(|&i| list[i as usize].ids.is_none())
            .collect();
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
            Group {
                sel,
                next,
                reach,
                late,
                units: Vec::new(),
            }
        };
        let mut out = ChromaSwitch {
            lights_id,
            palette,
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
        let mut prop_groups: Option<Vec<Vec<u32>>> = None;
        let selected: Vec<Option<Vec<u32>>> = list
            .iter()
            .map(|e| {
                if let Some(p) = &e.prop_ids {
                    let groups = prop_groups.get_or_insert_with(|| propagation_groups(units));
                    let mut set: Vec<u32> = p
                        .iter()
                        .filter_map(|&k| groups.get(k.max(0) as usize).filter(|_| k >= 0))
                        .flatten()
                        .copied()
                        .collect();
                    set.sort_unstable();
                    set.dedup();
                    Some(set)
                } else {
                    e.ids.as_ref().map(|ids| {
                        let mut set: Vec<u32> = ids
                            .iter()
                            .map(|&id| {
                                table
                                    .and_then(|t| t.get(&(id as i64)).copied())
                                    .unwrap_or(id as i64)
                            })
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
        let mut targeting: Vec<Vec<u32>> = vec![Vec::new(); n as usize];
        for (i, s) in selected.iter().enumerate() {
            for &u in s.iter().flatten() {
                targeting[u as usize].push(i as u32);
            }
        }
        let broadcast: Vec<u32> = (0..list.len() as u32)
            .filter(|&i| selected[i as usize].is_none())
            .collect();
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
        let reach = broadcast
            .first()
            .map_or(f32::INFINITY, |&i| list[i as usize].t);
        out.aux = Some(make_group(broadcast, 0, reach, false));
        out.list = list;
        out
    }

    pub(super) fn soft_refresh(&self, gr: &Group, t_e: f32, upper: f32) -> (f32, Option<Span>) {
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

    pub(super) fn colorizer_after(&self, ei: u32, t: f32) -> Option<Color> {
        let n = self.segs.partition_point(|s| s.i <= ei);
        self.seg_color(n.checked_sub(1), t)
    }

    pub(super) fn colorizer_at(&self, t: f32) -> Option<Color> {
        let n = self.segs.partition_point(|s| s.t <= t);
        self.seg_color(n.checked_sub(1), t)
    }

    pub(super) fn seg_color(&self, si: Option<usize>, t: f32) -> Option<Color> {
        match self.segs.get(si?)?.kind {
            SegKind::Null => None,
            SegKind::Color(c) => Some(c),
            SegKind::Grad(g) => Some(grad_color(&g, t)),
        }
    }

    pub fn group_color(
        &self,
        gr: &Group,
        now: f32,
        boost: &BoostTimeline,
        clock: &Clock,
    ) -> Sample {
        let list = &self.list;
        let mut j = gr.sel.partition_point(|&i| list[i as usize].t <= now) as isize - 1;
        let mut cap = f32::INFINITY;
        while j >= 0 && value_case(list[gr.sel[j as usize] as usize].value) == Case::None {
            cap = list[gr.sel[j as usize] as usize].t;
            j -= 1;
        }
        if j < 0 {
            // RegisterLight: GetNormalColor(0) at the off intensity (unless _lightOnStart)
            let color = if gr.late {
                CLEAR
            } else {
                let c = self.palette.normal(0, None, false);
                if self.light_on_start {
                    c
                } else {
                    with_alpha(c, self.off)
                }
            };
            return Sample {
                color,
                changed_at: f32::NEG_INFINITY,
                changed_ord: u32::MAX,
                pre_event: true,
            };
        }
        let j = j as usize;
        let ei = gr.sel[j];
        let e = &list[ei as usize];
        let (soft, span) = self.soft_refresh(gr, e.t, if now < cap { now } else { cap });
        let (c, boost_on) = if soft > e.t {
            let c = match span {
                Some(s) if s.cut && soft == s.b => {
                    Some(grad_color(&s.grad, clock.frame_before(soft)))
                }
                _ => self.colorizer_at(soft),
            };
            (c, boost.active_at(soft))
        } else {
            (self.colorizer_after(ei, e.t), boost.active_at(e.t))
        };
        let next = gr.next[j];
        let (color, tween_end) = self.event_color(
            e,
            (next >= 0).then(|| &list[next as usize]),
            c,
            boost_on,
            now,
            clock,
        );
        let changed_at = if now < tween_end {
            now
        } else if tween_end > soft {
            tween_end
        } else {
            soft
        };
        let changed_ord = if changed_at == e.t { e.ord } else { u32::MAX };
        Sample {
            color,
            changed_at,
            changed_ord,
            pre_event: false,
        }
    }

    /// Refresh's value switch + CheckNextEventForFadeBetter for event `e`
    pub(super) fn event_color(
        &self,
        e: &ChromaEv,
        next: Option<&ChromaEv>,
        c: Option<Color>,
        boost: bool,
        now: f32,
        clock: &Clock,
    ) -> (Color, f32) {
        let (v, float_value) = (e.value, e.float_value);
        let kase = value_case(v);
        if kase == Case::Flash || kase == Case::Fade {
            let mut from = self.palette.highlight(v, c, boost);
            from[3] *= float_value;
            let mut to = self.palette.normal(v, c, boost);
            to[3] = if kase == Case::Flash {
                to[3] * float_value
            } else {
                self.off * float_value
            };
            let duration = if kase == Case::Flash { 0.6 } else { 1.5 };
            let start_time = clock.delivery_time(e.t);
            let ease = e.easing.unwrap_or(if kase == Case::Flash {
                Easing::OutCubic
            } else {
                Easing::OutExpo
            });
            let k = ease.apply(((now - start_time) / duration).clamp(0.0, 1.0));
            return (lerp_color(from, to, k, e.hsv), start_time + duration);
        }
        // Chroma's OFF always takes color0, at _offColorIntensity · floatValue
        let mut out = self
            .palette
            .normal(if kase == Case::Off { 0 } else { v }, c, boost);
        out[3] = if kase == Case::Off {
            self.off * float_value
        } else {
            out[3] * float_value
        };
        let Some(n) = next.filter(|n| matches!(n.value, 4 | 8 | 12)) else {
            return (out, e.t);
        };
        // fade to the next event: its own color × the light multiplier
        let nt = color_type(n.value);
        let mut to = match (nt != 2, n.color) {
            (true, Some(col)) => mul(col, self.palette.mult[nt + if boost { 2 } else { 0 }]),
            _ => self.palette.base_normal(n.value, boost),
        };
        to[3] *= n.float_value;
        let from = if kase == Case::Off {
            with_alpha(to, 0.0)
        } else {
            out
        };
        let seg = n.t - e.t;
        let k = e.easing.unwrap_or(Easing::Linear).apply(if seg > 0.0 {
            ((now - e.t) / seg).clamp(0.0, 1.0)
        } else {
            1.0
        });
        (lerp_color(from, to, k, e.hsv), n.t)
    }
}

/// LightColorizer.LightsPropagationGrouped: units grouped by their propagation key
pub(super) fn propagation_groups(units: &[(Option<i64>, Option<i64>)]) -> Vec<Vec<u32>> {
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
