mod item;
mod msdf;

pub use msdf::{DomText, MsdfFont};

use bsr_shell_core::number::{js_number, js_to_fixed};

use crate::overlay_quad::{OverlayQuad, QuadKind};
use item::{hex_rgb, Placement, TextItem, TextItemOptions, TEXT};

/// Indices into Player.score_hud().
mod score_hud {
    pub const SCORE: usize = 0;
    pub const MULTIPLIER: usize = 2;
    pub const MULTIPLIER_PROGRESS: usize = 3;
    pub const COMBO: usize = 4;
    pub const MISSES: usize = 6;
    pub const ACCURACY: usize = 7;
    pub const ENERGY: usize = 8;
    pub const FC_ACCURACY: usize = 9;
}

/// Index into Player.camera_state().
const CAMERA_HUD_YAW: usize = 8;
const FADE_DELAY_MS: f64 = 250.0;
const FADE_MS: f64 = 750.0;
const RING_FILL_MS: f64 = 100.0;

fn fade_in(ms: f64) -> f64 {
    let t = ((ms - FADE_DELAY_MS) / FADE_MS).max(0.0).min(1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powf(3.0) / 2.0
    }
}

/// /(\d)(?=(\d{3})+$)/g -> '$1 ': a space every three digits from the right.
fn group_thousands(digits: &str) -> String {
    let chars: Vec<char> = digits.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        out.push(c);
        let rest = &chars[i + 1..];
        if c.is_ascii_digit()
            && !rest.is_empty()
            && rest.len().is_multiple_of(3)
            && rest.iter().all(char::is_ascii_digit)
        {
            out.push(' ');
        }
    }
    out
}

#[derive(Clone, Debug, Default)]
pub struct HudUi {
    pub session: bool,
    pub preview: bool,
    pub paused: bool,
    pub finished: bool,
    pub fps: f64,
    pub replay_fps: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct HudSettings {
    pub show_hud: bool,
    pub show_fps: bool,
    /// lightshowMode 'full-lightshow': no scores, title or restart button.
    pub lightshow_only: bool,
}

#[derive(Clone, Copy, Default)]
struct RingFill {
    shown: f64,
    target: f64,
    from: f64,
    since: f64,
}

pub struct Hud {
    font: MsdfFont,
    score: TextItem,
    fps: TextItem,
    misses: TextItem,
    combo: TextItem,
    accuracy: TextItem,
    fc_accuracy: TextItem,
    multiplier: TextItem,
    title: TextItem,
    button_label: TextItem,
    energy: f64,
    energy_visible: bool,
    ring: RingFill,
    ring_visible: bool,
    pub button_visible: bool,
    pub button_hover: bool,
    last_key: String,
    session_since: Option<f64>,
}

impl Hud {
    pub fn new(font_json: &str) -> Result<Hud, String> {
        let font = MsdfFont::from_json(font_json)?;
        let small = TextItemOptions {
            width: 4.0,
            letter_spacing: -2.0,
            ..TEXT
        };
        let big = TextItemOptions {
            width: 1.0,
            scale: 5.0,
            letter_spacing: -2.0,
            line_height: Some(40.0),
            ..TEXT
        };
        let label = TextItemOptions {
            width: 1.0,
            wrap_count: 17.0,
            letter_spacing: 1.0,
            ..TEXT
        };
        let mut button_label = TextItem::new(&font, [0.0, 1.1, 2.0], label);
        button_label.set_text(&font, "RESTART SONG");
        Ok(Hud {
            score: TextItem::new(&font, [1.8, 0.3, 4.0], small),
            fps: TextItem::new(&font, [1.8, 2.0, 4.0], small),
            misses: TextItem::new(&font, [-1.8, 2.0, 4.0], big),
            combo: TextItem::new(&font, [-1.8, 1.2, 4.0], big),
            accuracy: TextItem::new(
                &font,
                [-1.8, 0.3, 4.0],
                TextItemOptions {
                    line_height: None,
                    ..big
                },
            ),
            fc_accuracy: TextItem::new(
                &font,
                [-1.8, 0.0, 4.0],
                TextItemOptions { scale: 3.0, ..big },
            ),
            multiplier: TextItem::new(
                &font,
                [1.8, 1.2, 4.0],
                TextItemOptions {
                    line_height: None,
                    ..big
                },
            ),
            title: TextItem::new(
                &font,
                [0.0, 2.92, 2.29],
                TextItemOptions {
                    width: 4.0,
                    rotates: false,
                    ..label
                },
            ),
            button_label,
            energy: -1.0,
            energy_visible: false,
            ring: RingFill::default(),
            ring_visible: false,
            button_visible: false,
            button_hover: false,
            last_key: String::new(),
            session_since: None,
            font,
        })
    }

    /// `now` in ms.
    pub fn update(
        &mut self,
        ui: &HudUi,
        settings: HudSettings,
        score_hud: &[f32],
        camera: &[f32],
        now: f64,
    ) -> Option<Vec<f32>> {
        let values: Option<Vec<f64>> = (ui.session && !ui.preview)
            .then(|| score_hud.iter().map(|&v| v as f64).collect())
            .filter(|values: &Vec<f64>| {
                !values.is_empty() && settings.show_hud && !settings.lightshow_only
            });
        let show_hud = values.is_some();
        match values {
            Some(values) => self.show_scores(&values, now),
            None => {
                self.misses.visible = false;
                self.fc_accuracy.visible = false;
            }
        }
        for item in [
            &mut self.score,
            &mut self.combo,
            &mut self.accuracy,
            &mut self.multiplier,
        ] {
            item.visible = show_hud;
        }
        self.energy_visible = show_hud;
        self.ring_visible = show_hud;
        let ring = self.ring;
        let eased = ((now - ring.since) / RING_FILL_MS).min(1.0);
        self.ring.shown = ring.from + (ring.target - ring.from) * eased;
        self.fps.visible = ui.session && settings.show_fps;
        if settings.show_fps && ui.fps != 0.0 && !ui.fps.is_nan() {
            let text = if ui.preview {
                format!("FPS\nyour: {}", js_number(ui.fps))
            } else {
                format!(
                    "FPS\nyour: {}\nreplay: {}",
                    js_number(ui.fps),
                    js_number(ui.replay_fps)
                )
            };
            self.fps.set_text(&self.font, &text);
        }
        let status_visible = !settings.lightshow_only;
        let title = if !status_visible {
            None
        } else if ui.finished {
            Some("THE END")
        } else if ui.paused {
            Some("PAUSED")
        } else {
            None
        };
        if let Some(title) = title {
            self.title.set_text(&self.font, title);
        }
        self.title.visible = title.is_some() && ui.session;
        self.button_visible = status_visible && ui.finished;
        self.session_since = if ui.session {
            self.session_since.or(Some(now))
        } else {
            None
        };
        self.emit_world(camera, now)
    }

    fn show_scores(&mut self, values: &[f64], now: f64) {
        use score_hud::*;
        let font = &self.font;
        let misses = values[MISSES];
        let score = js_number((values[SCORE] + 0.5).floor());
        self.score.set_text(font, &group_thousands(&score));
        self.combo
            .set_text(font, &format!("COMBO\n{}", js_number(values[COMBO])));
        self.accuracy
            .set_text(font, &js_to_fixed(values[ACCURACY] * 100.0, 2));
        self.multiplier
            .set_text(font, &format!("{}x", js_number(values[MULTIPLIER])));
        self.misses
            .set_text(font, &format!("Misses\n{}", js_number(misses)));
        self.fc_accuracy.set_text(
            font,
            &format!("FC {}", js_to_fixed(values[FC_ACCURACY] * 100.0, 2)),
        );
        self.energy = (values[ENERGY] * 1000.0 + 0.5).floor() / 1000.0;
        let progress = if values[MULTIPLIER] >= 8.0 {
            1.0
        } else {
            values[MULTIPLIER_PROGRESS]
        };
        if progress != self.ring.target {
            self.ring = RingFill {
                shown: self.ring.shown,
                target: progress,
                from: self.ring.shown,
                since: now,
            };
        }
        self.misses.visible = misses > 0.0;
        self.fc_accuracy.visible = misses > 0.0;
    }

    pub fn faded_in(&self, now: f64) -> bool {
        self.session_since
            .is_some_and(|since| fade_in(now - since) >= 1.0)
    }

    fn shown_key(&self, yaw: f64, fade: f64) -> String {
        let text = |item: &TextItem| {
            if item.visible {
                format!("|{}", item.text.as_deref().unwrap_or("null"))
            } else {
                "|-".into()
            }
        };
        let number = |visible: bool, value: f64| {
            if visible {
                format!("|{}", js_number(value))
            } else {
                "|-".into()
            }
        };
        let mut key = format!("{},{}", js_number(yaw), js_number(fade));
        key += &text(&self.score);
        key += &text(&self.fps);
        key += &text(&self.misses);
        key += &text(&self.combo);
        key += &text(&self.accuracy);
        key += &text(&self.fc_accuracy);
        key += &number(self.energy_visible, self.energy);
        key += &text(&self.multiplier);
        key += &number(self.ring_visible, self.ring.shown);
        key += &text(&self.title);
        key += match (self.button_visible, self.button_hover) {
            (false, _) => "|-",
            (true, true) => "|h",
            (true, false) => "|",
        };
        key
    }

    fn emit_world(&mut self, camera: &[f32], now: f64) -> Option<Vec<f32>> {
        let yaw_degrees = camera.get(CAMERA_HUD_YAW).map_or(0.0, |&v| v as f64);
        let yaw_degrees = if yaw_degrees == 0.0 || yaw_degrees.is_nan() {
            0.0
        } else {
            yaw_degrees
        };
        let fade = self.session_since.map_or(0.0, |since| fade_in(now - since));
        let key = self.shown_key(yaw_degrees, fade);
        if key == self.last_key {
            return None;
        }
        self.last_key = key;
        let yaw = (yaw_degrees * std::f64::consts::PI) / 180.0;
        // V8's Math.cos / sin are fdlibm's.
        let (cos, sin) = (libm::cos(yaw), libm::sin(yaw));
        let turn = |v: [f64; 3]| [v[0] * cos + v[2] * sin, v[1], -v[0] * sin + v[2] * cos];
        let placement = |position: [f64; 3], rotates: bool| {
            if rotates {
                Placement {
                    anchor: turn(position),
                    right: turn([1.0, 0.0, 0.0]),
                }
            } else {
                Placement {
                    anchor: position,
                    right: [1.0, 0.0, 0.0],
                }
            }
        };
        let mut out: Vec<f64> = Vec::new();
        let text = |item: &TextItem, out: &mut Vec<f64>| {
            if item.visible {
                let opacity = if item.rotates { fade } else { 1.0 };
                item.emit(out, &placement(item.position, item.rotates), opacity, 0.0);
            }
        };
        text(&self.score, &mut out);
        text(&self.fps, &mut out);
        text(&self.misses, &mut out);
        text(&self.combo, &mut out);
        text(&self.accuracy, &mut out);
        text(&self.fc_accuracy, &mut out);
        if self.energy_visible {
            let bar = placement([0.0, -0.2, 4.0], true);
            let filled = self.energy.max(0.0).min(1.0);
            let width = 1.5;
            if filled > 0.0 {
                OverlayQuad {
                    color: [1.0, self.energy, self.energy, 1.0],
                    ..bar.quad(-width / 2.0, 0.025, width * filled, 0.05, QuadKind::Solid)
                }
                .write(&mut out);
            }
            if filled < 1.0 {
                let u = -width / 2.0 + width * filled;
                OverlayQuad {
                    color: [0.0, 0.0, 0.0, 1.0],
                    ..bar.quad(u, 0.025, width * (1.0 - filled), 0.05, QuadKind::Solid)
                }
                .write(&mut out);
            }
        }
        text(&self.multiplier, &mut out);
        if self.ring_visible && self.ring.shown > 0.0 {
            let ring = placement([1.8, 1.37, 4.0], true);
            OverlayQuad {
                color: [136.0 / 255.0, 136.0 / 255.0, 170.0 / 255.0, 1.0],
                params: [0.7, self.ring.shown.min(1.0), 0.0, 0.0],
                ..ring.quad(-0.25, 0.25, 0.5, 0.5, QuadKind::Ring)
            }
            .write(&mut out);
        }
        text(&self.title, &mut out);
        if self.button_visible {
            let panel = placement([0.0, 1.1, 2.0], false);
            let [r, g, b] = if self.button_hover {
                hex_rgb("#FAFAFA")
            } else {
                hex_rgb("#CCCCCC")
            };
            OverlayQuad {
                color: [0.0, 0.0, 0.0, 0.6],
                color2: [r, g, b, 1.0],
                params: [400.0, 108.0, 6.0, 20.0],
                ..panel.quad(-0.5, 0.135, 1.0, 0.27, QuadKind::Panel)
            }
            .write(&mut out);
            self.button_label.emit(&mut out, &panel, 1.0, 0.08);
        }
        Some(out.into_iter().map(|v| v as f32).collect())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn groups_thousands() {
        assert_eq!(super::group_thousands("1234567"), "1 234 567");
        assert_eq!(super::group_thousands("123"), "123");
        assert_eq!(super::group_thousands("0"), "0");
    }
}
