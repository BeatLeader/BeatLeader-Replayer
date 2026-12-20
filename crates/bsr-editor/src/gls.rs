use crate::model::*;
use crate::track::{index_filter, ALL};
use bsr_game::lights::v3::preview::{box_elements, BoxShape, ElementPreview};
use serde::Deserialize;

pub struct BoxView<'a> {
    pub filter: &'a Filter,
    pub beat_param: f64,
    pub beat_type: i32,
    pub last_event_beat: f64,
    pub value_param: f64,
    pub value_type: i32,
    pub value_ease: i32,
}

impl<'a> From<&'a ColorBox> for BoxView<'a> {
    fn from(b: &'a ColorBox) -> Self {
        BoxView {
            filter: &b.f,
            beat_param: b.w,
            beat_type: b.d,
            last_event_beat: b.e.last().map_or(0.0, |e| e.b),
            value_param: b.r,
            value_type: b.t,
            value_ease: b.i,
        }
    }
}

impl<'a> From<&'a RotationBox> for BoxView<'a> {
    fn from(b: &'a RotationBox) -> Self {
        BoxView {
            filter: &b.f,
            beat_param: b.w,
            beat_type: b.d,
            last_event_beat: b.l.last().map_or(0.0, |e| e.b),
            value_param: b.s,
            value_type: b.t,
            value_ease: b.i,
        }
    }
}

impl<'a> From<&'a TranslationBox> for BoxView<'a> {
    fn from(b: &'a TranslationBox) -> Self {
        BoxView {
            filter: &b.f,
            beat_param: b.w,
            beat_type: b.d,
            last_event_beat: b.l.last().map_or(0.0, |e| e.b),
            value_param: b.s,
            value_type: b.t,
            value_ease: b.i,
        }
    }
}

pub fn preview(view: &BoxView, group_size: i32) -> Vec<ElementPreview> {
    let filter = index_filter(view.filter);
    box_elements(
        &BoxShape {
            filter: &filter,
            beat_param: view.beat_param as f32,
            beat_type: view.beat_type,
            last_event_beat: view.last_event_beat as f32,
            value_param: view.value_param as f32,
            value_type: view.value_type,
            value_ease: view.value_ease,
        },
        group_size,
    )
}

/// `n` points of an easing curve over 0..1, as the game eases (-1 and unknown ids: linear).
pub fn ease_curve(ease: i32, n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| bsr_game::unity_math::interpolate(i as f32 / (n.max(2) - 1) as f32, ease))
        .collect()
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetParams {
    pub name: String,
    pub group: i32,
    pub beat: f64,
    #[serde(default = "one")]
    pub length: f64,
    #[serde(default)]
    pub color: i32,
    #[serde(default = "one")]
    pub brightness: f64,
    #[serde(default)]
    pub axis: i32,
    #[serde(default)]
    pub amount: f64,
    #[serde(default)]
    pub seed: i32,
}

fn one() -> f64 {
    1.0
}

fn color_event(b: f64, i: i32, c: i32, s: f64) -> ColorEvent {
    ColorEvent {
        b,
        i,
        c,
        s,
        f: 0,
        sb: 0.0,
        sf: 0,
        e: None,
    }
}

fn color_box(f: Filter, w: f64, d: i32, e: Vec<ColorEvent>) -> ColorBox {
    ColorBox {
        f,
        w,
        d,
        r: 0.0,
        t: 1,
        b: 0,
        i: 0,
        e,
    }
}

pub const COLOR_PRESETS: [&str; 10] = [
    "on",
    "off",
    "flash",
    "fade",
    "chase",
    "chaseBack",
    "centerOut",
    "alternate",
    "strobe",
    "sparkle",
];

pub const ROTATION_PRESETS: [&str; 3] = ["sweep", "fan", "reset"];
pub const TRANSLATION_PRESETS: [&str; 2] = ["slide", "reset"];

pub fn color_preset(p: &PresetParams) -> Option<Group<ColorBox>> {
    let (c, s, len) = (p.color, p.brightness, p.length.max(1.0 / 64.0));
    let other = if c == 0 { 1 } else { 0 };
    let tail = (len / 4.0).min(0.25);
    let boxes = match p.name.as_str() {
        "on" => vec![color_box(ALL, 0.0, 1, vec![color_event(0.0, 0, c, s)])],
        "off" => vec![color_box(ALL, 0.0, 1, vec![color_event(0.0, 0, c, 0.0)])],
        "flash" => vec![color_box(
            ALL,
            0.0,
            1,
            vec![
                color_event(0.0, 0, c, s * 1.5),
                color_event(len, 1, c, s * 0.5),
            ],
        )],
        "fade" => vec![color_box(
            ALL,
            0.0,
            1,
            vec![color_event(0.0, 0, c, s), color_event(len, 1, c, 0.0)],
        )],
        "chase" | "chaseBack" => vec![color_box(
            Filter {
                r: (p.name == "chaseBack") as i32,
                ..ALL
            },
            len,
            1,
            vec![color_event(0.0, 0, c, s), color_event(tail, 1, c, 0.0)],
        )],
        "centerOut" => [1, 0]
            .into_iter()
            .enumerate()
            .map(|(half, reversed)| {
                color_box(
                    Filter {
                        f: 1,
                        p: 2,
                        t: half as i32,
                        r: reversed,
                        ..ALL
                    },
                    len,
                    1,
                    vec![color_event(0.0, 0, c, s), color_event(tail, 1, c, 0.0)],
                )
            })
            .collect(),
        "alternate" => vec![
            color_box(
                Filter {
                    f: 2,
                    p: 0,
                    t: 2,
                    ..ALL
                },
                0.0,
                1,
                vec![color_event(0.0, 0, c, s)],
            ),
            color_box(
                Filter {
                    f: 2,
                    p: 1,
                    t: 2,
                    ..ALL
                },
                0.0,
                1,
                vec![color_event(0.0, 0, other, s)],
            ),
        ],
        "strobe" => vec![color_box(
            ALL,
            0.0,
            1,
            vec![
                ColorEvent {
                    f: 8,
                    ..color_event(0.0, 0, c, s)
                },
                color_event(len, 0, c, 0.0),
            ],
        )],
        "sparkle" => vec![color_box(
            Filter {
                f: 2,
                p: 0,
                t: 1,
                n: 2,
                s: p.seed,
                l: 0.5,
                ..ALL
            },
            len,
            1,
            vec![color_event(0.0, 0, c, s), color_event(tail, 1, c, 0.0)],
        )],
        _ => return None,
    };
    Some(Group {
        b: p.beat,
        g: p.group,
        e: boxes,
        custom_data: None,
    })
}

pub fn rotation_preset(p: &PresetParams) -> Option<Group<RotationBox>> {
    let len = p.length.max(1.0 / 64.0);
    let event = |b: f64, use_previous: i32, e: i32, r: f64| RotationEvent {
        b,
        p: use_previous,
        e,
        l: 0,
        r,
        o: 0,
    };
    let (events, spread, spread_type) = match p.name.as_str() {
        "sweep" => (
            vec![event(0.0, 1, -1, 0.0), event(len, 0, 3, p.amount)],
            0.0,
            1,
        ),
        "fan" => (vec![event(0.0, 0, -1, 0.0)], p.amount, 1),
        "reset" => (vec![event(0.0, 0, -1, 0.0)], 0.0, 1),
        _ => return None,
    };
    Some(Group {
        b: p.beat,
        g: p.group,
        custom_data: None,
        e: vec![RotationBox {
            f: ALL,
            w: 0.0,
            d: 1,
            s: spread,
            t: spread_type,
            b: 1,
            i: 0,
            a: p.axis,
            r: 0,
            l: events,
        }],
    })
}

pub fn translation_preset(p: &PresetParams) -> Option<Group<TranslationBox>> {
    let len = p.length.max(1.0 / 64.0);
    let events = match p.name.as_str() {
        "slide" => vec![
            TranslationEvent {
                b: 0.0,
                p: 1,
                e: -1,
                t: 0.0,
            },
            TranslationEvent {
                b: len,
                p: 0,
                e: 3,
                t: p.amount,
            },
        ],
        "reset" => vec![TranslationEvent {
            b: 0.0,
            p: 0,
            e: -1,
            t: 0.0,
        }],
        _ => return None,
    };
    Some(Group {
        b: p.beat,
        g: p.group,
        custom_data: None,
        e: vec![TranslationBox {
            f: ALL,
            w: 0.0,
            d: 1,
            s: 0.0,
            t: 1,
            b: 0,
            i: 0,
            a: p.axis,
            r: 0,
            l: events,
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn division_halves() {
        let f = Filter {
            f: 1,
            p: 2,
            t: 1,
            ..ALL
        };
        let b = color_box(f, 1.0, 1, vec![color_event(0.0, 0, 0, 1.0)]);
        let elements: Vec<i32> = preview(&(&b).into(), 10)
            .iter()
            .map(|e| e.element)
            .collect();
        assert_eq!(elements, vec![5, 6, 7, 8, 9]);
    }

    #[test]
    fn chase_spreads_over_the_length() {
        let g = color_preset(&PresetParams {
            name: "chase".into(),
            group: 0,
            beat: 4.0,
            length: 2.0,
            color: 0,
            brightness: 1.0,
            axis: 0,
            amount: 0.0,
            seed: 0,
        })
        .unwrap();
        let p = preview(&(&g.e[0]).into(), 5);
        assert_eq!(p.len(), 5);
        assert!(p.windows(2).all(|w| w[1].delay_beats > w[0].delay_beats));
        assert!(p[4].delay_beats <= 2.0);
    }
}
