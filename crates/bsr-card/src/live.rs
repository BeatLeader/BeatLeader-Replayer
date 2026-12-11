//! The live stream card (beatleader-server docs/live-preview-v2.html), for player links with ?live=: the streamer top
//! left with the avatar and a LIVE pill, what they're doing on the right, the channel's about line along the bottom,
//! viewers (or Offline) in the tab, rows of small logos behind.

use serde::Deserialize;
use tiny_skia::{Color, PathBuilder, Pixmap};

use crate::fonts::{Family, FontSet};
use crate::images;
use crate::kit;
use crate::layout::{self as l, Area, Colors, Shadow, View};
use crate::overlay;
use crate::paint::{
    self, baseline_px, fixed2, Chip, ChipFill, Kicker, Picture, Tab, TabIcon, Text, CHIP,
};
use crate::raster::Soft;
use crate::render::{draw_body, Images};
use crate::replay::{self, BottomLine};
use crate::score::{Rgb, DEFAULT_LEFT_COLOR, DEFAULT_RIGHT_COLOR};
use crate::shapes::{self, Icon};
use crate::text::{self, Clamped, Line};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveCard {
    /// "playing", "menu" or "offline".
    pub state: String,
    #[serde(default)]
    pub viewers: u64,
    pub player_name: String,
    #[serde(default)]
    pub avatar: Option<String>,
    /// The avatar effect's picture and its CSS hue-rotate and saturate.
    #[serde(default)]
    pub effect: Option<String>,
    #[serde(default)]
    pub hue: f32,
    #[serde(default = "one")]
    pub saturation: f32,
    #[serde(default)]
    pub left: Option<String>,
    #[serde(default)]
    pub right: Option<String>,
    /// The map being played, else the last one.
    #[serde(default)]
    pub cover: Option<String>,
    /// While playing.
    #[serde(default)]
    pub song: Option<LiveSong>,
    /// In the menu: what they're doing, and the last map played.
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub last_song: String,
    /// The channel's about line.
    #[serde(default)]
    pub about: String,
}

fn one() -> f32 {
    1.0
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveSong {
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub mapper: String,
    /// BeatSaver's key.
    #[serde(default)]
    pub key: String,
    /// Its game name (ExpertPlus).
    pub difficulty: String,
    /// When ranked.
    #[serde(default)]
    pub stars: Option<f64>,
}

const LIVE_RED: Rgb = Rgb(0xE8, 0x24, 0x3C);
const LIVE_RING: f32 = 3.0;

/// `.live-pill`, centred under the avatar.
const PILL_CENTER: f32 = 143.0;
const PILL_TOP: f32 = 191.0;
const PILL_HEIGHT: f32 = 20.0;
const PILL_PAD: (f32, f32) = (7.0, 9.0);
const PILL_RADIUS: f32 = 6.0;
const PILL_GAP: f32 = 5.0;
const PILL_DOT: f32 = 6.0;
const PILL_TEXT: f32 = 11.0;
const PILL_TRACKING_EM: f32 = 0.14;
const PILL_SHADOW: Shadow = Shadow {
    y: 4.0,
    blur: 12.0,
    alpha: 0.4,
};
const PILL_OFF: (Rgb, f32) = (Rgb(52, 52, 62), 0.92);
const PILL_OFF_TEXT: f32 = 0.8;
const PILL_OFF_DOT: f32 = 0.45;

/// `.now`: a centred column.
const NOW: Area = Area {
    left: 251.0,
    top: 40.0,
    width: 236.0,
    height: 160.0,
};
const NOW_GAP: f32 = 7.0;
const BIG_LINE: f32 = 1.1;
const BIG_SIZES: (f32, f32) = (26.0, 16.0);
const BIG_TWO_LINES: f32 = 17.0;
const STATUS_SIZES: (f32, f32) = (26.0, 15.0);
const SUB_TEXT: f32 = 13.0;
const SUB_OPACITY: f32 = 0.75;
const CHIPS_MARGIN: f32 = 2.0;

/// The about line: the song's slot, quieter.
const ABOUT_SIZES: (f32, f32) = (21.0, 15.0);
const ABOUT_TWO_LINES: f32 = 15.0;
const ABOUT_OPACITY: f32 = 0.88;

impl LiveCard {
    fn live(&self) -> bool {
        self.state != "offline"
    }

    fn colors(&self) -> (Rgb, Rgb) {
        let parse = |color: &Option<String>, default| {
            color.as_deref().and_then(Rgb::parse_hex).unwrap_or(default)
        };
        (
            parse(&self.left, DEFAULT_LEFT_COLOR),
            parse(&self.right, DEFAULT_RIGHT_COLOR),
        )
    }

    fn tab(&self) -> (Icon, String) {
        if self.live() {
            (
                Icon::Eye,
                format!("{} watching", kit::grouped(self.viewers)),
            )
        } else {
            (Icon::Dot, "Offline".to_owned())
        }
    }

    fn pill_text(&self) -> &'static str {
        if self.live() {
            "LIVE"
        } else {
            "OFFLINE"
        }
    }

    /// The kicker's icon and text, the big line, the line under it.
    fn now(&self) -> (Icon, &'static str, String, String) {
        match (self.state.as_str(), &self.song) {
            ("playing", Some(song)) => (
                Icon::Play,
                "Now playing",
                song.name.clone(),
                format!("{} \u{b7} {}", song.author, song.mapper),
            ),
            ("offline", _) => (
                Icon::Dot,
                "Live channel",
                "Not live right now".to_owned(),
                "Past streams stay watchable".to_owned(),
            ),
            _ => (
                Icon::Dot,
                "Live now",
                self.status.clone(),
                if self.last_song.is_empty() {
                    String::new()
                } else {
                    format!("Last played {}", self.last_song)
                },
            ),
        }
    }

    fn chips(&self, fonts: &FontSet) -> Vec<Chip> {
        let Some(song) = self.song.as_ref().filter(|_| self.state == "playing") else {
            return Vec::new();
        };
        let difficulty = kit::difficulty(&song.difficulty);
        let stars = song.stars.filter(|stars| *stars > 0.0);
        let label = match stars {
            Some(stars) => format!("{} {}", difficulty.name, fixed2(stars)),
            None => difficulty.name,
        };
        vec![
            Chip::new(
                fonts,
                &CHIP,
                ChipFill::Difficulty {
                    color: difficulty.color,
                    off: false,
                },
                None,
                &label,
                stars.is_some(),
            ),
            Chip::new(
                fonts,
                &CHIP,
                ChipFill::Dark,
                None,
                &format!("!bsr {}", song.key),
                false,
            ),
        ]
    }

    pub fn image_urls(&self) -> Vec<&str> {
        [
            self.cover.as_deref(),
            self.avatar.as_deref(),
            self.effect.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    pub fn texts(&self) -> Vec<(String, Family)> {
        let (_, kicker, big, sub) = self.now();
        let mut texts = vec![
            (self.tab().1, Family::Tab),
            (self.pill_text().to_owned(), Family::Tab),
            (self.player_name.clone(), Family::Text),
            (kicker.to_uppercase(), Family::Text),
            (big, Family::Text),
            (sub, Family::Bold),
            (self.about.clone(), Family::Bold),
        ];
        if let Some(song) = &self.song {
            texts.push((
                format!(
                    "{} 0123456789. !bsr {}",
                    kit::difficulty(&song.difficulty).name,
                    song.key
                ),
                Family::Text,
            ));
        }
        texts
    }

    pub(crate) fn draw(&self, canvas: &mut Pixmap, view: &View, fonts: &FontSet, images: &Images) {
        let (icon, label) = self.tab();
        let tab = Tab::new(fonts, TabIcon::Shape(icon), &label, false);
        draw_body(
            canvas,
            view,
            fonts,
            images.get(self.cover.as_deref()),
            &Colors::kit(self.colors()),
            &tab,
            overlay::tiles(view),
        );

        let avatar = images.get(self.avatar.as_deref()).and_then(images::decode);
        let ring = self.live().then(|| (view.px(LIVE_RING), LIVE_RED));
        Picture::new(view, l::AVATAR, l::AVATAR.width / 2.0).draw_ringed(
            canvas,
            avatar,
            Some(&l::AVATAR_SHADOW),
            ring,
        );
        if let Some(bytes) = images.get(self.effect.as_deref()) {
            paint::draw_effect(canvas, view, bytes, self.hue, self.saturation);
        }
        self.draw_pill(canvas, view, fonts);
        replay::name(&self.player_name, fonts, view, Family::Text).draw(canvas);
        self.draw_now(canvas, view, fonts);
        replay::bottom_line(
            fonts,
            view,
            BottomLine {
                text: &self.about,
                sub: None,
                family: Family::Bold,
                sizes: ABOUT_SIZES,
                two_lines: ABOUT_TWO_LINES,
                opacity: ABOUT_OPACITY,
            },
        )
        .draw(canvas);
    }

    fn draw_pill(&self, canvas: &mut Pixmap, view: &View, fonts: &FontSet) {
        let label = Line {
            shaped: fonts
                .shape(self.pill_text(), Family::Tab)
                .spaced(PILL_TRACKING_EM),
            size: PILL_TEXT,
        };
        let width = PILL_PAD.0 + PILL_DOT + PILL_GAP + label.width() + PILL_PAD.1;
        let left = PILL_CENTER - width / 2.0;
        let Some(rect) = paint::css_rect(view, left, PILL_TOP, width, PILL_HEIGHT) else {
            return;
        };
        let radius = view.px(PILL_RADIUS);
        let Some(shape) = shapes::rounded_rect(rect, radius) else {
            return;
        };
        let sigma = view.px(PILL_SHADOW.blur / 2.0);
        let mut soft = Soft::new(rect, sigma, 2);
        soft.add(&shape, 1.0);
        soft.blur(sigma);
        let canvas_width = canvas.width() as usize;
        soft.shade(
            canvas.data_mut(),
            canvas_width,
            view.px(PILL_SHADOW.y),
            PILL_SHADOW.alpha,
            |x, y| 1.0 - paint::rounded_rect_coverage(rect, radius, x, y),
        );
        let (fill, ink, dot) = if self.live() {
            (paint::rgba(LIVE_RED, 1.0), 1.0, 1.0)
        } else {
            (
                paint::rgba(PILL_OFF.0, PILL_OFF.1),
                PILL_OFF_TEXT,
                PILL_OFF_DOT,
            )
        };
        paint::fill(canvas, &shape, fill);
        let dot_center = (
            view.px(left + PILL_PAD.0 + PILL_DOT / 2.0),
            view.px(PILL_TOP + PILL_HEIGHT / 2.0),
        );
        if let Some(circle) =
            PathBuilder::from_circle(dot_center.0, dot_center.1, view.px(PILL_DOT / 2.0))
        {
            paint::fill(
                canvas,
                &circle,
                Color::from_rgba(1.0, 1.0, 1.0, dot).unwrap_or(Color::WHITE),
            );
        }
        let line_height = l::LINE * PILL_TEXT;
        let mut text = Text::new(fonts, view, &[]);
        text.push(
            &label,
            left + PILL_PAD.0 + PILL_DOT + PILL_GAP,
            baseline_px(
                fonts,
                view,
                Family::Tab,
                PILL_TEXT,
                PILL_TOP + (PILL_HEIGHT - line_height) / 2.0,
                line_height,
                0.0,
            ),
            ink,
        );
        text.draw(canvas);
    }

    /// The kicker, the big line, the line under it and (playing) the chips, as a column centred in NOW.
    fn draw_now(&self, canvas: &mut Pixmap, view: &View, fonts: &FontSet) {
        let (icon, kicker_text, big_text, sub_text) = self.now();
        let kicker = Kicker::new(fonts, Some(icon), kicker_text);
        let shaped = fonts.shape(&big_text, Family::Text);
        let playing = self.state == "playing" && self.song.is_some();
        let one = |line: Line| Clamped {
            lines: vec![line],
            ellipsis: 0.0,
        };
        let (big, size) = if playing {
            let (size, fits) = text::fit_size(shaped.width, NOW.width, BIG_SIZES);
            if fits {
                (one(Line { shaped, size }), size)
            } else {
                let size = BIG_TWO_LINES;
                (
                    text::clamped(fonts, &big_text, Family::Text, size, NOW.width),
                    size,
                )
            }
        } else {
            let (size, _) = text::fit_size(shaped.width, NOW.width, STATUS_SIZES);
            let line = text::ellipsized(fonts, &big_text, Family::Text, size, NOW.width);
            (one(line), size)
        };
        let sub = text::ellipsized(fonts, &sub_text, Family::Bold, SUB_TEXT, NOW.width);
        let chips = self.chips(fonts);
        let chips_height = if chips.is_empty() {
            0.0
        } else {
            CHIPS_MARGIN + paint::chip_rows_height(&chips, NOW.width, l::CHIPS_GAP)
        };

        let big_line = BIG_LINE * size;
        let sub_line = l::LINE * SUB_TEXT;
        let mut heights = vec![
            Kicker::height(),
            big_line * big.lines.len() as f32,
            sub_line,
        ];
        if !chips.is_empty() {
            heights.push(chips_height);
        }
        let total = heights.iter().sum::<f32>() + NOW_GAP * (heights.len() - 1) as f32;
        let mut top = NOW.top + (NOW.height - total) / 2.0;
        let center = NOW.center_x();

        kicker.draw(canvas, view, fonts, center, top);
        top += heights[0] + NOW_GAP;

        let mut out = Text::new(fonts, view, &l::TEXT_SHADOWS);
        for (i, line) in big.lines.iter().enumerate() {
            let line_top = top + i as f32 * big_line;
            out.push(
                line,
                center - big.align_width(i) / 2.0,
                baseline_px(fonts, view, Family::Text, size, line_top, big_line, 0.0),
                1.0,
            );
        }
        out.draw(canvas);
        top += heights[1] + NOW_GAP;

        let mut out = Text::new(fonts, view, &l::SMALL_SHADOWS);
        out.push(
            &sub,
            center - sub.width() / 2.0,
            baseline_px(fonts, view, Family::Bold, SUB_TEXT, top, sub_line, 0.0),
            SUB_OPACITY,
        );
        out.draw(canvas);
        top += heights[2] + NOW_GAP;

        if !chips.is_empty() {
            paint::draw_chip_rows(
                canvas,
                view,
                fonts,
                &chips,
                (NOW.left, top + CHIPS_MARGIN, NOW.width),
                l::CHIPS_GAP,
            );
        }
    }
}
