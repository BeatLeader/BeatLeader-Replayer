//! Basic light events -> LightSwitchEventEffect

use serde_json::Value;

use super::clock::{BoostTimeline, Clock};
use super::env::{boolv, f32v, i32v, Env};
use super::scheme::{with_alpha, Color, ColorScheme};
use crate::unity_math::{clamp01, interpolate};

/// EaseType (save-data numbering, umath::interpolate) of the flash and the fade.
const OUT_CUBIC: i32 = 8;
const OUT_EXPO: i32 = 17;
const LINEAR: i32 = 0;

#[derive(Clone, Copy, Debug)]
pub(crate) struct BasicEv {
    pub t: f32,
    pub value: i32,
    pub float_value: f32,
    pub ord: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Case {
    None,
    Off,
    On,
    Flash,
    Fade,
}

pub(super) fn value_case(v: i32) -> Case {
    match v {
        0 => Case::Off,
        1 | 4 | 5 | 8 | 9 | 12 => Case::On,
        2 | 6 | 10 => Case::Flash,
        -1 | 3 | 7 | 11 => Case::Fade,
        _ => Case::None,
    }
}

/// GetLightColorTypeFromEventDataValue: 0 Color0, 1 Color1, 2 ColorW.
pub(super) fn color_type(v: i32) -> usize {
    match v {
        5..=8 => 1,
        9..=12 => 2,
        _ => 0,
    }
}

/// A switch's colors: `light[i]` / `high[i]` = the _lightColor* / _highlightColor* colors, index
#[derive(Clone, Copy, Debug)]
pub(crate) struct Palette {
    light: [Color; 4],
    high: [Color; 4],
    w: [Color; 2],
}

impl Palette {
    /// LightSwitchEventEffect.GetNormalColor(value, boost).
    fn normal(&self, v: i32, b: usize) -> Color {
        self.pick(&self.light, v, b)
    }

    /// LightSwitchEventEffect.GetHighlightColor(value, boost).
    fn highlight(&self, v: i32, b: usize) -> Color {
        self.pick(&self.high, v, b)
    }

    fn pick(&self, colors: &[Color; 4], v: i32, b: usize) -> Color {
        let t = color_type(v);
        if t == 2 {
            self.w[b]
        } else {
            colors[t + 2 * b]
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct State {
    from: [Color; 2],
    to: [Color; 2],
    tween: bool,
    t0: f32,
    dur: f32,
    ease: i32,
    /// The song time of the event's own SetColor.
    set_t: f32,
    /// A RestartTween state: starts at the delivery frame of `t0`.
    restart: bool,
}

pub(crate) struct Switch {
    pub lights_id: i32,
    list: Vec<BasicEv>,
    init: State,
    states: Vec<State>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct IdSample {
    pub color: Color,
    /// Song time of the last SetColorForId (every frame while a tween runs).
    pub changed_at: f32,
    pub changed_ord: u32,
}

impl Switch {
    pub fn palette(env: &Env, switch_tag: &Value, scheme: &ColorScheme) -> Option<Palette> {
        let c = &switch_tag["colors"];
        let get = |k: &str| env.color_ref(&c[k], scheme);
        let light = [
            get("lightColor0")?,
            get("lightColor1")?,
            get("lightColor0Boost")?,
            get("lightColor1Boost")?,
        ];
        let high = [
            get("highlightColor0")?,
            get("highlightColor1")?,
            get("highlightColor0Boost")?,
            get("highlightColor1Boost")?,
        ];
        Some(Palette {
            light,
            high,
            w: [scheme.for_type(2, false), scheme.for_type(2, true)],
        })
    }

    pub fn new(switch_tag: &Value, palette: Palette, list: Vec<BasicEv>) -> Switch {
        if switch_tag["classic"].is_object() {
            return Self::classic(switch_tag, palette, list);
        }
        let off = f32v(&switch_tag["offColorIntensity"], 0.0);
        let light_on_start = boolv(&switch_tag["lightOnStart"], false);
        let mut c0 = palette.normal(0, 0);
        let mut c1 = palette.normal(0, 1);
        if !light_on_start {
            c0[3] = off;
            c1[3] = off;
        }
        let init = State {
            from: [c0, c1],
            to: [c0, c1],
            tween: false,
            t0: 0.0,
            dur: 0.0,
            ease: LINEAR,
            set_t: f32::NEG_INFINITY,
            restart: false,
        };
        let mut states = Vec::with_capacity(list.len());
        let mut s = init;
        let fv_alpha =
            |c: Color, float_value: f32| with_alpha(c, (c[3] as f64 * float_value as f64) as f32);
        for i in 0..list.len() {
            let e = list[i];
            let (v, float_value) = (e.value, e.float_value);
            let kase = value_case(v);
            match kase {
                Case::None => {}
                Case::Flash | Case::Fade => {
                    let from = [
                        fv_alpha(palette.highlight(v, 0), float_value),
                        fv_alpha(palette.highlight(v, 1), float_value),
                    ];
                    let to = if kase == Case::Flash {
                        [
                            fv_alpha(palette.normal(v, 0), float_value),
                            fv_alpha(palette.normal(v, 1), float_value),
                        ]
                    } else {
                        let a = (off as f64 * float_value as f64) as f32;
                        [
                            with_alpha(palette.normal(v, 0), a),
                            with_alpha(palette.normal(v, 1), a),
                        ]
                    };
                    let (dur, ease) = if kase == Case::Flash {
                        (0.6, OUT_CUBIC)
                    } else {
                        (1.5, OUT_EXPO)
                    };
                    s = State {
                        from,
                        to,
                        tween: true,
                        t0: e.t,
                        dur,
                        ease,
                        set_t: e.t,
                        restart: true,
                    };
                }
                Case::Off | Case::On => {
                    let to = if kase == Case::Off {
                        let a = (off as f64 * float_value as f64) as f32;
                        [with_alpha(s.to[0], a), with_alpha(s.to[1], a)]
                    } else {
                        [
                            fv_alpha(palette.normal(v, 0), float_value),
                            fv_alpha(palette.normal(v, 1), float_value),
                        ]
                    };
                    // CheckNextEventForFade: the next same-type event (any value) with 4 / 8 / 12
                    let next = list.get(i + 1).filter(|n| matches!(n.value, 4 | 8 | 12));
                    s = match next {
                        Some(n) => {
                            let nc = [
                                fv_alpha(palette.normal(n.value, 0), n.float_value),
                                fv_alpha(palette.normal(n.value, 1), n.float_value),
                            ];
                            let from = if kase == Case::Off {
                                [with_alpha(nc[0], 0.0), with_alpha(nc[1], 0.0)]
                            } else {
                                to
                            };
                            State {
                                from,
                                to: nc,
                                tween: true,
                                t0: e.t,
                                dur: n.t - e.t,
                                ease: LINEAR,
                                set_t: e.t,
                                restart: false,
                            }
                        }
                        None => State {
                            from: to,
                            to,
                            tween: false,
                            t0: e.t,
                            dur: 0.0,
                            ease: LINEAR,
                            set_t: e.t,
                            restart: false,
                        },
                    };
                }
            }
            states.push(s);
        }
        Switch {
            lights_id: i32v(&switch_tag["lightsId"], -1),
            list,
            init,
            states,
        }
    }

    fn classic(switch_tag: &Value, pal: Palette, list: Vec<BasicEv>) -> Switch {
        let c = &switch_tag["classic"];
        let off = super::scheme::color_of(&c["offColor"]).unwrap_or([0.0, 0.0, 0.0, 1.0]);
        let sat = f32v(&c["brightSaturation"], 0.6);
        let mult =
            |side: usize| super::scheme::color_of(&c["brightMultiplier"][side]).unwrap_or([1.0; 4]);
        let mult = [mult(0), mult(1)];
        let (on_dur, fade_dur, off_dur) = (
            f32v(&c["onDuration"], 0.005),
            f32v(&c["fadeDuration"], 0.5),
            f32v(&c["offDuration"], 0.5),
        );
        let start = i32v(&c["startValue"], 1);
        let normal = |v: i32| [pal.normal(v, 0), pal.normal(v, 1)];
        let brighten = |v: i32| {
            normal(v).map(|x| {
                let (b, m) = (classic_bright(x, sat), mult[(v >= 5) as usize]);
                [b[0] * m[0], b[1] * m[1], b[2] * m[2], b[3]]
            })
        };
        let init = State {
            from: normal(start),
            to: normal(start),
            tween: false,
            t0: 0.0,
            dur: 0.0,
            ease: LINEAR,
            set_t: f32::NEG_INFINITY,
            restart: false,
        };
        let mut states = Vec::with_capacity(list.len());
        let mut s = init;
        for e in &list {
            let cur = [
                Self::classic_color(&s, e.t, 0),
                Self::classic_color(&s, e.t, 1),
            ];
            let next = match e.value {
                0 => Some((cur, [off, off], off_dur)),
                1 | 2 | 5 | 6 => Some((cur, normal(e.value), on_dur)),
                3 | 7 => Some((brighten(e.value), normal(e.value), fade_dur)),
                _ => None,
            };
            if let Some((from, to, dur)) = next {
                s = State {
                    from,
                    to,
                    tween: true,
                    t0: e.t,
                    dur,
                    ease: LINEAR,
                    set_t: e.t,
                    restart: false,
                };
            }
            states.push(s);
        }
        Switch {
            lights_id: i32v(&switch_tag["lightsId"], -1),
            list,
            init,
            states,
        }
    }

    fn classic_color(s: &State, now: f32, b: usize) -> Color {
        if !s.tween || s.dur <= 0.0 {
            return s.to[b];
        }
        let p = clamp01(((now as f64 - s.t0 as f64) / s.dur as f64) as f32);
        super::scheme::lerp_unclamped(s.from[b], s.to[b], p)
    }

    /// The color LightWithIdManager holds for the switch's id
    pub fn sample(&self, now: f32, boost: &BoostTimeline, clock: &Clock) -> IdSample {
        let n = self.list.partition_point(|e| e.t <= now);
        let i = n.checked_sub(1);
        let s = i.map_or(&self.init, |i| &self.states[i]);
        let b = boost.active_at(now) as usize;
        let to = s.to[b];
        let mut end = s.set_t;
        let color = if s.tween {
            let from = s.from[b];
            let t0 = if s.restart {
                clock.delivery_time(s.t0)
            } else {
                s.t0
            };
            end = t0 + s.dur;
            let p = if s.dur > 0.0 {
                clamp01(((now as f64 - t0 as f64) / s.dur as f64) as f32)
            } else {
                1.0
            };
            let k = interpolate(p, s.ease);
            super::scheme::lerp_unclamped(from, to, k)
        } else {
            to
        };
        let mut ca = if now < end { now } else { end };
        if let Some(t) = boost.last_toggle_at_or_before(now) {
            if t > ca {
                ca = t;
            }
        }
        let ord = match i {
            Some(i) if ca == self.list[i].t => self.list[i].ord,
            _ => u32::MAX,
        };
        IdSample {
            color,
            changed_at: ca,
            changed_ord: ord,
        }
    }
}

pub(crate) fn classic_bright(x: Color, sat: f32) -> Color {
    let v = x[0].max(x[1]).max(x[2]);
    let vb = v.max(1.0);
    let ch = |c: f32| {
        if v > 0.0 {
            vb * (1.0 - sat * (1.0 - c / v))
        } else {
            vb
        }
    };
    [ch(x[0]), ch(x[1]), ch(x[2]), x[3]]
}

/// OneTimeLightColorEffect: one SetColorForId at the scene start
pub(crate) fn startup_color(env: &Env, entry: &Value, scheme: &ColorScheme) -> Option<Color> {
    let c = env.color_ref(&entry["color"], scheme)?;
    Some(with_alpha(c, f32v(&entry["alpha"], c[3])))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pal() -> Palette {
        let red = [1.0, 0.0, 0.0, 0.75];
        let blue = [0.0, 0.0, 1.0, 0.75];
        Palette {
            light: [red, blue, red, blue],
            high: [
                [1.0, 0.5, 0.5, 1.0],
                [0.5, 0.5, 1.0, 1.0],
                [1.0; 4],
                [1.0; 4],
            ],
            w: [[0.7, 0.7, 0.7, 1.0]; 2],
        }
    }

    fn ev(t: f32, value: i32) -> BasicEv {
        BasicEv {
            t,
            value,
            float_value: 1.0,
            ord: 0,
        }
    }

    #[test]
    fn switch_cases() {
        let sw: Value = serde_json::json!({"eventType": 1, "lightsId": 4, "offColorIntensity": 0.0, "lightOnStart": false});
        let s = Switch::new(
            &sw,
            pal(),
            vec![
                ev(1.0, 1),
                ev(2.0, 6),
                ev(4.0, 0),
                ev(5.0, 5),
                ev(6.0, 8),
                ev(7.0, 42),
            ],
        );
        let clock = Clock::default();
        let boost = BoostTimeline::default();
        let c = s.sample(0.5, &boost, &clock).color;
        assert_eq!(c, [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(s.sample(1.5, &boost, &clock).color, [1.0, 0.0, 0.0, 0.75]);
        // flash 6: highlight Color1 at its start, OutCubic over 0.6 s to normal
        assert_eq!(s.sample(2.0, &boost, &clock).color, [0.5, 0.5, 1.0, 1.0]);
        let mid = s.sample(2.3, &boost, &clock);
        assert!(mid.color[0] < 0.5 && mid.color[0] > 0.0 && mid.changed_at == 2.3);
        assert_eq!(s.sample(3.0, &boost, &clock).color, [0.0, 0.0, 1.0, 0.75]);
        assert_eq!(s.sample(4.5, &boost, &clock).color, [0.0, 0.0, 1.0, 0.0]);
        let f = s.sample(5.5, &boost, &clock).color;
        assert!((f[3] - 0.75).abs() < 1e-6);
        assert_eq!(
            s.sample(7.5, &boost, &clock).color,
            s.sample(6.9, &boost, &clock).color
        );
        let s2 = Switch::new(&sw, pal(), vec![ev(1.0, 0), ev(3.0, 4)]);
        let c = s2.sample(2.0, &boost, &clock).color;
        assert_eq!(c, [1.0, 0.0, 0.0, 0.375]);
    }

    #[test]
    fn classic_switch_fades_as_master() {
        let sw: Value = serde_json::json!({"eventType": 0, "lightsId": 1, "classic": {"offColor": [0.1, 0.2, 0.1, 1.0], "brightSaturation": 0.6, "startValue": 1}});
        let s = Switch::new(
            &sw,
            pal(),
            vec![ev(1.0, 0), ev(2.0, 5), ev(3.0, 7), ev(4.0, 4), ev(5.0, 2)],
        );
        let (clock, boost) = (Clock::default(), BoostTimeline::default());
        let at = |t: f32| s.sample(t, &boost, &clock).color;
        let close = |a: Color, b: Color| a.iter().zip(&b).all(|(x, y)| (x - y).abs() < 1e-5);
        assert_eq!(at(0.5), [1.0, 0.0, 0.0, 0.75]);
        assert!(close(at(1.25), [0.55, 0.1, 0.05, 0.875]), "{:?}", at(1.25));
        assert_eq!(at(1.6), [0.1, 0.2, 0.1, 1.0]);
        assert_eq!(at(2.01), [0.0, 0.0, 1.0, 0.75]);
        assert!(close(at(3.0), [0.4, 0.4, 1.0, 0.75]), "{:?}", at(3.0));
        assert!(close(at(3.25), [0.2, 0.2, 1.0, 0.75]), "{:?}", at(3.25));
        let b = classic_bright([32.0 / 255.0, 100.0 / 255.0, 168.0 / 255.0, 1.0], 0.6)
            .map(|c| (c * 255.0).round());
        assert_eq!(b, [131.0, 193.0, 255.0, 255.0]);
        let sw: Value = serde_json::json!({"eventType": 0, "lightsId": 1, "classic": {"brightSaturation": 0.6, "brightMultiplier": [[0.5, 1.0, 1.0, 1.0], [1.0, 0.5, 1.0, 1.0]]}});
        let s = Switch::new(&sw, pal(), vec![ev(1.0, 3), ev(2.0, 7)]);
        assert!(
            close(s.sample(1.0, &boost, &clock).color, [0.5, 0.4, 0.4, 0.75]),
            "{:?}",
            s.sample(1.0, &boost, &clock).color
        );
        assert!(
            close(s.sample(2.0, &boost, &clock).color, [0.4, 0.2, 1.0, 0.75]),
            "{:?}",
            s.sample(2.0, &boost, &clock).color
        );
        assert_eq!(at(4.5), [0.0, 0.0, 1.0, 0.75]);
        assert_eq!(at(5.1), [1.0, 0.0, 0.0, 0.75]);
    }

    #[test]
    fn flash_starts_at_the_delivery_frame() {
        let sw: Value =
            serde_json::json!({"eventType": 1, "lightsId": 4, "offColorIntensity": 0.0});
        let s = Switch::new(&sw, pal(), vec![ev(1.0, 2)]);
        let clock = Clock::new(vec![0.0, 0.9, 1.05, 1.2]);
        let boost = BoostTimeline::default();
        assert_eq!(s.sample(1.05, &boost, &clock).color, [1.0, 0.5, 0.5, 1.0]);
    }
}
