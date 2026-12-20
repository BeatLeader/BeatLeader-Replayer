//! The mapper's view of a v3 light box: which lights it takes, in what order, and how it spreads its keys over them
//! in time (a chase) and in value (a fan). Edits write only what changed, so a box keeps its own encoding.

use crate::doc::Editing;
use crate::model::*;
use crate::track::{by_group, filter_elements, get, put, KeyRef, LightGroup};
use serde::{Deserialize, Serialize};

/// The fields of a box that shape its spread. `param` is the value distribution; `flip` exists on rotation and
/// translation boxes only.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub f: Filter,
    pub w: f64,
    pub d: i32,
    pub param: f64,
    pub t: i32,
    pub b: i32,
    pub i: i32,
    pub flip: Option<i32>,
    /// The box's last event beat (relative to its group): a wave chase ends this much before `w`.
    pub last: f64,
}

pub trait Shaped {
    fn shape(&self) -> Shape;
    fn set_shape(&mut self, s: &Shape);
}

macro_rules! shaped {
    ($t:ty, $param:ident, $events:ident, flip: $flip:tt) => {
        impl Shaped for $t {
            fn shape(&self) -> Shape {
                Shape {
                    f: self.f,
                    w: self.w,
                    d: self.d,
                    param: self.$param,
                    t: self.t,
                    b: self.b,
                    i: self.i,
                    flip: shaped!(@get self, $flip),
                    last: self.$events.last().map_or(0.0, |e| e.b),
                }
            }
            fn set_shape(&mut self, s: &Shape) {
                self.f = s.f;
                self.w = s.w;
                self.d = s.d;
                self.$param = s.param;
                self.t = s.t;
                self.b = s.b;
                self.i = s.i;
                shaped!(@set self, s, $flip);
            }
        }
    };
    (@get $self:ident, true) => {
        Some($self.r)
    };
    (@get $self:ident, false) => {
        None
    };
    (@set $self:ident, $s:ident, true) => {
        if let Some(r) = $s.flip {
            $self.r = r;
        }
    };
    (@set $self:ident, $s:ident, false) => {};
}

shaped!(ColorBox, r, e, flip: false);
shaped!(RotationBox, s, l, flip: true);
shaped!(TranslationBox, s, l, flip: true);
shaped!(FxBox, s, l, flip: false);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Order {
    Forward,
    Backward,
    Shuffled,
}

/// How a box spreads its keys. `chase` and `fan` count over all the lights, or from one light to the next when
/// `perLight`; `chaseSteps`/`fanSteps` are the lights (or blocks) they count over.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Spread {
    pub order: Order,
    pub seed: i32,
    /// The lights act in this many blocks; 0: each light alone.
    pub blocks: i32,
    /// The share of the chosen lights used: 1 all.
    pub share: f64,
    /// Not all used: picked at random rather than the first ones (a shuffled order picks at random anyway).
    pub pick_random: bool,
    /// Not all used: the chase and fan count the used lights only. None: one does and the other does not.
    pub close_gaps: Option<bool>,
    pub chase: f64,
    pub chase_per_light: bool,
    pub chase_steps: i32,
    pub fan: f64,
    pub fan_per_light: bool,
    pub fan_steps: i32,
    /// The fan reaches the box's first key too.
    pub fan_first: bool,
    pub fan_ease: i32,
    pub flip: Option<bool>,
}

/// The lights to take, counted from the first light: a filter's kind and params.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
pub struct Pick {
    pub f: i32,
    pub p: i32,
    pub t: i32,
}

/// A spread edit: only the fields given change.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SpreadPatch {
    pub lights: Option<Pick>,
    pub order: Option<Order>,
    pub seed: Option<i32>,
    pub blocks: Option<i32>,
    pub share: Option<f64>,
    pub pick_random: Option<bool>,
    pub close_gaps: Option<bool>,
    pub chase: Option<f64>,
    pub chase_per_light: Option<bool>,
    pub fan: Option<f64>,
    pub fan_per_light: Option<bool>,
    pub fan_first: Option<bool>,
    pub fan_ease: Option<i32>,
    pub flip: Option<bool>,
}

fn ceil_div(a: i32, b: i32) -> i32 {
    (a + b - 1) / b
}

/// The blocks the filter's params count in a group of `count` lights.
fn blocks_of(f: &Filter, count: i32) -> i32 {
    let size = if f.c <= 0 { 1 } else { ceil_div(count, f.c) };
    if size <= 0 {
        0
    } else {
        ceil_div(count, size)
    }
}

/// The steps a filter takes and how many of them it uses (bsr-game `build_filter`).
fn steps(f: &Filter, count: i32) -> (i32, i32) {
    let n = blocks_of(f, count);
    if n <= 0 {
        return (0, 0);
    }
    let all = match f.f {
        1 => {
            let section = ceil_div(n, f.p.max(1));
            if f.r > 0 {
                let s = n - section * f.t - 1;
                (s - (s - section + 1).max(0)).abs() + 1
            } else {
                let s = section * f.t;
                ((n - 1).min(s + section - 1) - s).abs() + 1
            }
        }
        2 => {
            let span = n - f.p;
            if span <= 0 {
                0
            } else if f.t == 0 {
                1
            } else {
                ceil_div(span, f.t)
            }
        }
        _ => 0,
    };
    let used = if f.l == 0.0 || f.l == 1.0 {
        all
    } else {
        (all as f32 * f.l as f32).ceil() as i32
    };
    (all, used)
}

fn shuffled(f: &Filter) -> bool {
    f.n != 0 && f.n & 1 == 0
}

fn share(f: &Filter) -> f64 {
    if f.l <= 0.0 || f.l >= 1.0 {
        1.0
    } else {
        f.l
    }
}

fn close_gaps(f: &Filter) -> Option<bool> {
    match f.d & 3 {
        0 => Some(false),
        3 => Some(true),
        _ => None,
    }
}

fn chase_steps(f: &Filter, count: i32) -> i32 {
    let (all, used) = steps(f, count);
    if f.d & 1 != 0 {
        used.min(all)
    } else {
        all
    }
}

fn fan_steps(f: &Filter, count: i32) -> i32 {
    let (all, used) = steps(f, count);
    if f.d & 2 != 0 {
        used.min(all)
    } else {
        all
    }
}

/// The delay of the chase's last step.
fn chase_total(s: &Shape, count: i32) -> f64 {
    if s.d == 1 {
        (s.w - s.last).max(0.0)
    } else {
        s.w * (chase_steps(&s.f, count) - 1).max(0) as f64
    }
}

/// The fan's last step, without easing.
fn fan_total(s: &Shape, count: i32) -> f64 {
    if s.t == 1 {
        s.param
    } else {
        s.param * (fan_steps(&s.f, count) - 1).max(0) as f64
    }
}

impl Spread {
    pub fn of(s: &Shape, count: i32) -> Spread {
        let f = &s.f;
        Spread {
            order: if shuffled(f) {
                Order::Shuffled
            } else if f.r > 0 {
                Order::Backward
            } else {
                Order::Forward
            },
            seed: f.s,
            blocks: f.c,
            share: share(f),
            pick_random: f.n & 2 != 0 && !shuffled(f),
            close_gaps: close_gaps(f),
            chase: if s.d == 1 {
                (s.w - s.last).max(0.0)
            } else {
                s.w
            },
            chase_per_light: s.d != 1,
            chase_steps: chase_steps(f, count),
            fan: s.param,
            fan_per_light: s.t != 1,
            fan_steps: fan_steps(f, count),
            fan_first: s.b != 0,
            fan_ease: s.i,
            flip: s.flip.map(|r| r != 0),
        }
    }
}

/// A filter taking the same lights as `f` from the other end; None when the format has none.
pub fn reversed(f: &Filter, count: i32) -> Option<Filter> {
    let want = filter_elements(f, count);
    if want.is_empty() {
        return None;
    }
    let flipped = Filter {
        r: if f.r > 0 { 0 } else { 1 },
        ..*f
    };
    let n = blocks_of(f, count);
    let natural = match f.f {
        1 => Filter {
            t: f.p.max(1) - 1 - f.t,
            ..flipped
        },
        _ => {
            let (all, _) = steps(f, count);
            Filter {
                p: n - 1 - (f.p + (all - 1).max(0) * f.t),
                ..flipped
            }
        }
    };
    let candidates = [flipped, natural].into_iter().chain(
        [f.f, 3 - f.f]
            .into_iter()
            .filter(|k| *k == 1 || *k == 2)
            .flat_map(move |kind| {
                (0..=n).flat_map(move |p| {
                    (0..=n).map(move |t| Filter {
                        f: kind,
                        p,
                        t,
                        ..flipped
                    })
                })
            }),
    );
    candidates
        .into_iter()
        .find(|g| (g.f != 1 || g.p >= 1) && filter_elements(g, count) == want)
}

impl SpreadPatch {
    /// Applies the patch to a box shape of a group of `count` lights.
    pub fn apply(&self, s: &mut Shape, count: i32) {
        let now = Spread::of(s, count);
        if let Some(pick) = self.lights {
            let forward = Filter {
                f: pick.f,
                p: pick.p,
                t: pick.t,
                r: 0,
                ..s.f
            };
            if filter_elements(&forward, count) != filter_elements(&s.f, count) {
                s.f = if s.f.r > 0 {
                    reversed(&forward, count).unwrap_or(forward)
                } else {
                    forward
                };
            }
        }
        if let Some(order) = self.order.filter(|o| *o != now.order) {
            match order {
                Order::Shuffled => s.f.n = 2,
                _ => {
                    if shuffled(&s.f) {
                        s.f.n = 0;
                    }
                    let backward = order == Order::Backward;
                    if (s.f.r > 0) != backward {
                        s.f = reversed(&s.f, count).unwrap_or(Filter {
                            r: backward as i32,
                            ..s.f
                        });
                    }
                }
            }
        }
        if let Some(seed) = self.seed {
            s.f.s = seed;
        }
        if let Some(blocks) = self.blocks.filter(|b| *b != s.f.c) {
            s.f.c = blocks.max(0);
        }
        if let Some(v) = self.share.filter(|v| *v != share(&s.f)) {
            s.f.l = if v >= 1.0 { 0.0 } else { v.max(0.0) };
        }
        if let Some(v) = self.pick_random {
            if !shuffled(&s.f) && (s.f.n & 2 != 0) != v {
                s.f.n = if v { 3 } else { 0 };
            }
        }
        if let Some(v) = self.close_gaps.filter(|v| close_gaps(&s.f) != Some(*v)) {
            s.f.d = (s.f.d & !3) | if v { 3 } else { 0 };
        }
        if let Some(per) = self.chase_per_light.filter(|p| *p != (s.d != 1)) {
            let total = chase_total(s, count);
            if per {
                s.d = 2;
                s.w = total / (chase_steps(&s.f, count) - 1).max(1) as f64;
            } else {
                s.d = 1;
                s.w = if total == 0.0 { 0.0 } else { total + s.last };
            }
        }
        if let Some(v) = self.chase.filter(|v| *v != Spread::of(s, count).chase) {
            s.w = if s.d == 1 && v != 0.0 {
                v.max(0.0) + s.last
            } else {
                v
            };
        }
        if let Some(per) = self.fan_per_light.filter(|p| *p != (s.t != 1)) {
            let total = fan_total(s, count);
            if per {
                s.t = 2;
                s.param = total / (fan_steps(&s.f, count) - 1).max(1) as f64;
            } else {
                s.t = 1;
                s.param = total;
            }
        }
        if let Some(v) = self.fan {
            s.param = v;
        }
        if let Some(v) = self.fan_first {
            if (s.b != 0) != v {
                s.b = v as i32;
            }
        }
        if let Some(v) = self.fan_ease {
            s.i = v;
        }
        if let (Some(v), Some(r)) = (self.flip, s.flip) {
            if (r != 0) != v {
                s.flip = Some(v as i32);
            }
        }
    }
}

fn edit_of<G: LightGroup>(
    edit: &mut Editing,
    refs: &[KeyRef],
    count: i32,
    patch: &SpreadPatch,
) -> Result<usize, String> {
    let mut changed = 0;
    for (id, list) in by_group(refs, G::KIND) {
        let mut group: G = get(edit.diff, id)?;
        let mut boxes: Vec<usize> = list.iter().map(|(box_index, _)| *box_index).collect();
        boxes.dedup();
        let mut touched = false;
        for box_index in boxes {
            let Some(light_box) = group.boxes_mut().get_mut(box_index) else {
                continue;
            };
            let before = light_box.shape();
            let mut shape = before.clone();
            patch.apply(&mut shape, count);
            if shape != before {
                light_box.set_shape(&shape);
                changed += 1;
                touched = true;
            }
        }
        if touched {
            put(edit, id, group)?;
        }
    }
    Ok(changed)
}

/// Applies a spread edit to the boxes of these keys (a group of `count` lights); returns the boxes changed.
pub fn set_spread(
    edit: &mut Editing,
    refs: &[KeyRef],
    count: i32,
    patch: &SpreadPatch,
) -> Result<usize, String> {
    Ok(edit_of::<Group<ColorBox>>(edit, refs, count, patch)?
        + edit_of::<Group<RotationBox>>(edit, refs, count, patch)?
        + edit_of::<Group<TranslationBox>>(edit, refs, count, patch)?
        + edit_of::<FxGroup>(edit, refs, count, patch)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track::ALL;
    use bsr_game::lights::v3::preview::{box_elements, BoxShape};

    /// The lights a filter takes in the order the chase reaches them.
    fn reached(f: &Filter, count: i32) -> Vec<i32> {
        let filter = crate::track::index_filter(f);
        let mut out: Vec<(f32, i32)> = box_elements(
            &BoxShape {
                filter: &filter,
                beat_param: 1.0,
                beat_type: 2,
                last_event_beat: 0.0,
                value_param: 0.0,
                value_type: 1,
                value_ease: 0,
            },
            count,
        )
        .iter()
        .map(|e| (e.delay_beats, e.element))
        .collect();
        out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        out.into_iter().map(|(_, e)| e).collect()
    }

    fn shape(f: Filter, w: f64, d: i32, param: f64, t: i32, last: f64) -> Shape {
        Shape {
            f,
            w,
            d,
            param,
            t,
            b: 0,
            i: 0,
            flip: Some(0),
            last,
        }
    }

    fn step(p: i32, t: i32) -> Filter {
        Filter { f: 2, p, t, ..ALL }
    }

    #[test]
    fn wave_chase_counts_from_the_last_key() {
        let s = shape(ALL, 3.0, 1, 0.0, 1, 1.0);
        let v = Spread::of(&s, 8);
        assert_eq!((v.chase, v.chase_per_light, v.chase_steps), (2.0, false, 8));
        let mut s2 = s.clone();
        SpreadPatch {
            chase: Some(4.0),
            ..Default::default()
        }
        .apply(&mut s2, 8);
        assert_eq!(s2.w, 5.0);
    }

    #[test]
    fn switching_chase_mode_keeps_the_last_delay() {
        let mut s = shape(ALL, 3.5, 1, 0.0, 1, 0.0);
        SpreadPatch {
            chase_per_light: Some(true),
            ..Default::default()
        }
        .apply(&mut s, 8);
        assert_eq!((s.d, s.w), (2, 0.5));
        SpreadPatch {
            chase_per_light: Some(false),
            ..Default::default()
        }
        .apply(&mut s, 8);
        assert_eq!((s.d, s.w), (1, 3.5));
    }

    #[test]
    fn switching_fan_mode_keeps_the_last_value() {
        let mut s = shape(ALL, 0.0, 1, 90.0, 1, 0.0);
        SpreadPatch {
            fan_per_light: Some(true),
            ..Default::default()
        }
        .apply(&mut s, 4);
        assert_eq!((s.t, s.param), (2, 30.0));
    }

    #[test]
    fn backward_keeps_the_lights() {
        for (f, count) in [
            (step(1, 0), 8),
            (step(1, 2), 8),
            (
                Filter {
                    f: 1,
                    p: 2,
                    t: 0,
                    ..ALL
                },
                8,
            ),
            (
                Filter {
                    f: 1,
                    p: 2,
                    t: 0,
                    ..ALL
                },
                5,
            ),
            (
                Filter {
                    f: 1,
                    p: 4,
                    t: 1,
                    ..ALL
                },
                8,
            ),
            (ALL, 6),
        ] {
            let mut s = shape(f, 0.0, 1, 0.0, 1, 0.0);
            SpreadPatch {
                order: Some(Order::Backward),
                ..Default::default()
            }
            .apply(&mut s, count);
            assert_eq!(s.f.r, 1, "{f:?}");
            assert_eq!(
                filter_elements(&s.f, count),
                filter_elements(&f, count),
                "{f:?}"
            );
            let mut back = reached(&f, count);
            back.reverse();
            assert_eq!(reached(&s.f, count), back, "{f:?}");
        }
    }

    #[test]
    fn backward_without_an_equal_filter_flips_the_order() {
        // lights 4..6 of 7: no reversed filter takes exactly these
        let f = Filter {
            f: 1,
            p: 3,
            t: 1,
            ..ALL
        };
        assert_eq!(reversed(&f, 7), None);
        let mut s = shape(f, 0.0, 1, 0.0, 1, 0.0);
        SpreadPatch {
            order: Some(Order::Backward),
            ..Default::default()
        }
        .apply(&mut s, 7);
        assert_eq!(s.f, Filter { r: 1, ..f });
    }

    #[test]
    fn lights_keep_the_order() {
        let mut s = shape(Filter { r: 1, ..ALL }, 0.0, 1, 0.0, 1, 0.0);
        SpreadPatch {
            lights: Some(Pick { f: 2, p: 0, t: 2 }),
            ..Default::default()
        }
        .apply(&mut s, 8);
        assert_eq!(filter_elements(&s.f, 8), vec![0, 2, 4, 6]);
        assert_eq!(reached(&s.f, 8), vec![6, 4, 2, 0]);
    }

    #[test]
    fn unchanged_patch_writes_nothing() {
        let mut f = step(1, 3);
        f.l = 1.0;
        f.n = 1;
        f.d = 1;
        let s = shape(f, 0.25, 0, 5.0, 0, 2.0);
        let v = Spread::of(&s, 12);
        let mut s2 = s.clone();
        full(&v, &f, 12).apply(&mut s2, 12);
        assert_eq!(s2, s);
    }

    /// Every field as read, the lights as the forward filter taking them.
    fn full(v: &Spread, f: &Filter, count: i32) -> SpreadPatch {
        let forward = if f.r > 0 {
            reversed(f, count)
        } else {
            Some(*f)
        };
        SpreadPatch {
            lights: forward.map(|f| Pick {
                f: f.f,
                p: f.p,
                t: f.t,
            }),
            order: Some(v.order),
            seed: Some(v.seed),
            blocks: Some(v.blocks),
            share: Some(v.share),
            pick_random: Some(v.pick_random),
            close_gaps: v.close_gaps,
            chase: Some(v.chase),
            chase_per_light: Some(v.chase_per_light),
            fan: Some(v.fan),
            fan_per_light: Some(v.fan_per_light),
            fan_first: Some(v.fan_first),
            fan_ease: Some(v.fan_ease),
            flip: v.flip,
        }
    }
}
