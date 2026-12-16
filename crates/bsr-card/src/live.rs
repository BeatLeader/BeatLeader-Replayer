//! The live stream card: the streamer with a LIVE pill, what they're doing, their about line, viewers in the tab.

use serde::Deserialize;
use tiny_skia::{PathBuilder, Pixmap};

use crate::colors::{Rgb, DEFAULT_LEFT_COLOR, DEFAULT_RIGHT_COLOR};
use crate::fonts::{Family, FontSet};
use crate::images;
use crate::kit::{self, fixed2};
use crate::layout::{self, Colors, Shadow, View, INFO, INFO_GAP};
use crate::overlay;
use crate::paint::{
    self, baseline_px, Chip, ChipFill, ChipRows, Kicker, Picture, RoundedRect, Tab, TabIcon, Text,
    CHIP,
};
use crate::preview::Images;
use crate::render::draw_body;
use crate::shapes::Icon;
use crate::slots::{self, BottomLine};
use crate::text::{self, Clamped, Line};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveCard {
    state: LiveState,
    #[serde(default)]
    viewers: u64,
    player_name: String,
    #[serde(default)]
    avatar: Option<String>,
    /// The avatar effect's picture and its hue rotation and saturation.
    #[serde(default)]
    effect: Option<String>,
    #[serde(default)]
    hue: f32,
    #[serde(default = "full_saturation")]
    saturation: f32,
    #[serde(default)]
    left: Option<String>,
    #[serde(default)]
    right: Option<String>,
    /// The map being played, else the last one.
    #[serde(default)]
    cover: Option<String>,
    /// While playing.
    #[serde(default)]
    song: Option<LiveSong>,
    /// In the menu: what they're doing, and the last map played.
    #[serde(default)]
    status: String,
    #[serde(default)]
    last_song: String,
    /// The channel's about line.
    #[serde(default)]
    about: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum LiveState {
    Playing,
    Offline,
    /// Any other state too.
    #[serde(other)]
    Menu,
}

fn full_saturation() -> f32 {
    1.0
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LiveSong {
    name: String,
    #[serde(default)]
    author: String,
    #[serde(default)]
    mapper: String,
    /// BeatSaver's key.
    #[serde(default)]
    key: String,
    /// Its game name (ExpertPlus).
    difficulty: String,
    /// When ranked.
    #[serde(default)]
    stars: Option<f64>,
}

/// What the column on the right shows.
struct Now {
    icon: Icon,
    kicker: &'static str,
    big: String,
    sub: String,
}

const LIVE_RED: Rgb = Rgb(0xE8, 0x24, 0x3C);
const LIVE_RING: f32 = 3.0;

/// Centred under the avatar.
const PILL_CENTER: f32 = 143.0;
const PILL_TOP: f32 = 191.0;
const PILL_HEIGHT: f32 = 20.0;
const PILL_PAD_LEFT: f32 = 7.0;
const PILL_PAD_RIGHT: f32 = 9.0;
const PILL_RADIUS: f32 = 6.0;
const PILL_GAP: f32 = 5.0;
const PILL_DOT: f32 = 6.0;
const PILL_TEXT_SIZE: f32 = 11.0;
const PILL_TRACKING_EM: f32 = 0.14;
const PILL_SHADOW: Shadow = Shadow {
    y: 4.0,
    blur: 12.0,
    alpha: 0.4,
};
const PILL_OFF_COLOR: Rgb = Rgb(52, 52, 62);
const PILL_OFF_ALPHA: f32 = 0.92;
const PILL_OFF_TEXT: f32 = 0.8;
const PILL_OFF_DOT: f32 = 0.45;

const BIG_LINE_HEIGHT: f32 = 1.1;
const BIG_SIZES: (f32, f32) = (26.0, 16.0);
const BIG_TWO_LINE_SIZE: f32 = 17.0;
const STATUS_SIZES: (f32, f32) = (26.0, 15.0);
const SUB_TEXT_SIZE: f32 = 13.0;
const SUB_OPACITY: f32 = 0.75;
const CHIPS_MARGIN: f32 = 2.0;

/// The about line: the song's slot, quieter.
const ABOUT_SIZES: (f32, f32) = (21.0, 15.0);
const ABOUT_TWO_LINE_SIZE: f32 = 15.0;
const ABOUT_OPACITY: f32 = 0.88;

impl LiveCard {
    fn live(&self) -> bool {
        self.state != LiveState::Offline
    }

    /// The song while playing.
    fn playing(&self) -> Option<&LiveSong> {
        self.song
            .as_ref()
            .filter(|_| self.state == LiveState::Playing)
    }

    fn colors(&self) -> (Rgb, Rgb) {
        (
            Rgb::parse_or(self.left.as_deref(), DEFAULT_LEFT_COLOR),
            Rgb::parse_or(self.right.as_deref(), DEFAULT_RIGHT_COLOR),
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

    fn pill_label(&self) -> &'static str {
        if self.live() {
            "LIVE"
        } else {
            "OFFLINE"
        }
    }

    fn now(&self) -> Now {
        if let Some(song) = self.playing() {
            return Now {
                icon: Icon::Play,
                kicker: "Now playing",
                big: song.name.clone(),
                sub: format!("{} \u{b7} {}", song.author, song.mapper),
            };
        }
        match self.state {
            LiveState::Offline => Now {
                icon: Icon::Dot,
                kicker: "Live channel",
                big: "Not live right now".to_owned(),
                sub: "Past streams stay watchable".to_owned(),
            },
            LiveState::Playing | LiveState::Menu => Now {
                icon: Icon::Dot,
                kicker: "Live now",
                big: self.status.clone(),
                sub: if self.last_song.is_empty() {
                    String::new()
                } else {
                    format!("Last played {}", self.last_song)
                },
            },
        }
    }

    fn chips(&self, fonts: &FontSet) -> Vec<Chip> {
        let Some(song) = self.playing() else {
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

    pub(crate) fn image_urls(&self) -> Vec<&str> {
        [
            self.cover.as_deref(),
            self.avatar.as_deref(),
            self.effect.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    pub(crate) fn texts(&self) -> Vec<(String, Family)> {
        let now = self.now();
        let mut texts = vec![
            (self.tab().1, Family::Tab),
            (self.pill_label().to_owned(), Family::Tab),
            (self.player_name.clone(), Family::Text),
            (now.kicker.to_uppercase(), Family::Text),
            (now.big, Family::Text),
            (now.sub, Family::Bold),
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
            &Colors::sabers(self.colors()),
            &tab,
            overlay::tiles(view),
        );

        let avatar = images.get(self.avatar.as_deref()).and_then(images::decode);
        let ring = self.live().then(|| (view.px(LIVE_RING), LIVE_RED));
        Picture::new(view, layout::AVATAR, layout::AVATAR.width / 2.0).draw_ringed(
            canvas,
            avatar,
            Some(&layout::AVATAR_SHADOW),
            ring,
        );
        if let Some(bytes) = images.get(self.effect.as_deref()) {
            paint::draw_effect(canvas, view, bytes, self.hue, self.saturation);
        }
        self.draw_pill(canvas, view, fonts);
        slots::name(&self.player_name, fonts, view, Family::Text).draw(canvas);
        self.draw_now(canvas, view, fonts);
        slots::bottom_line(
            fonts,
            view,
            BottomLine {
                text: &self.about,
                sub: None,
                family: Family::Bold,
                sizes: ABOUT_SIZES,
                two_line_size: ABOUT_TWO_LINE_SIZE,
                opacity: ABOUT_OPACITY,
            },
        )
        .draw(canvas);
    }

    fn draw_pill(&self, canvas: &mut Pixmap, view: &View, fonts: &FontSet) {
        let label = Line {
            shaped: fonts
                .shape(self.pill_label(), Family::Tab)
                .spaced(PILL_TRACKING_EM),
            size: PILL_TEXT_SIZE,
        };
        let width = PILL_PAD_LEFT + PILL_DOT + PILL_GAP + label.width() + PILL_PAD_RIGHT;
        let left = PILL_CENTER - width / 2.0;
        let Some(rect) = paint::css_rect(view, left, PILL_TOP, width, PILL_HEIGHT) else {
            return;
        };
        let rounded = RoundedRect {
            rect,
            radius: view.px(PILL_RADIUS),
        };
        let Some(shape) = rounded.path() else {
            return;
        };
        rounded.shadow(canvas, view, &shape, &PILL_SHADOW, 2);
        let (fill, ink, dot) = if self.live() {
            (paint::rgba(LIVE_RED, 1.0), 1.0, 1.0)
        } else {
            (
                paint::rgba(PILL_OFF_COLOR, PILL_OFF_ALPHA),
                PILL_OFF_TEXT,
                PILL_OFF_DOT,
            )
        };
        paint::fill(canvas, &shape, fill);
        let dot_center = (
            view.px(left + PILL_PAD_LEFT + PILL_DOT / 2.0),
            view.px(PILL_TOP + PILL_HEIGHT / 2.0),
        );
        if let Some(circle) =
            PathBuilder::from_circle(dot_center.0, dot_center.1, view.px(PILL_DOT / 2.0))
        {
            paint::fill(canvas, &circle, paint::white(dot));
        }
        let line_height = layout::LINE_HEIGHT * PILL_TEXT_SIZE;
        let mut text = Text::new(fonts, view, &[]);
        text.push(
            &label,
            left + PILL_PAD_LEFT + PILL_DOT + PILL_GAP,
            baseline_px(
                fonts,
                view,
                Family::Tab,
                PILL_TEXT_SIZE,
                PILL_TOP + (PILL_HEIGHT - line_height) / 2.0,
                line_height,
                0.0,
            ),
            ink,
        );
        text.draw(canvas);
    }

    /// The kicker, the big line, the line under it and (playing) the chips, as a column centred in INFO.
    fn draw_now(&self, canvas: &mut Pixmap, view: &View, fonts: &FontSet) {
        let now = self.now();
        let kicker = Kicker::new(fonts, Some(now.icon), now.kicker);
        let shaped = fonts.shape(&now.big, Family::Text);
        let one_line = |line: Line| Clamped {
            lines: vec![line],
            ellipsis: 0.0,
        };
        let (big, size) = if self.playing().is_some() {
            let (size, fits) = text::fit_size(shaped.width, INFO.width, BIG_SIZES);
            if fits {
                (one_line(Line { shaped, size }), size)
            } else {
                let size = BIG_TWO_LINE_SIZE;
                (
                    text::clamped(fonts, &now.big, Family::Text, size, INFO.width),
                    size,
                )
            }
        } else {
            let (size, _) = text::fit_size(shaped.width, INFO.width, STATUS_SIZES);
            let line = text::ellipsized(fonts, &now.big, Family::Text, size, INFO.width);
            (one_line(line), size)
        };
        let sub = text::ellipsized(fonts, &now.sub, Family::Bold, SUB_TEXT_SIZE, INFO.width);
        let chips = self.chips(fonts);
        let chip_rows = ChipRows::new(&chips, INFO.width, layout::CHIPS_GAP);

        let big_line = BIG_LINE_HEIGHT * size;
        let sub_line = layout::LINE_HEIGHT * SUB_TEXT_SIZE;
        let mut heights = vec![
            Kicker::height(),
            big_line * big.lines.len() as f32,
            sub_line,
        ];
        if !chips.is_empty() {
            heights.push(CHIPS_MARGIN + chip_rows.height());
        }
        let total = heights.iter().sum::<f32>() + INFO_GAP * (heights.len() - 1) as f32;
        let mut top = INFO.top + (INFO.height - total) / 2.0;
        let center = INFO.center_x();

        kicker.draw(canvas, view, fonts, center, top);
        top += heights[0] + INFO_GAP;

        let mut out = Text::new(fonts, view, &layout::TEXT_SHADOWS);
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
        top += heights[1] + INFO_GAP;

        let mut out = Text::new(fonts, view, &layout::SMALL_SHADOWS);
        out.push(
            &sub,
            center - sub.width() / 2.0,
            baseline_px(fonts, view, Family::Bold, SUB_TEXT_SIZE, top, sub_line, 0.0),
            SUB_OPACITY,
        );
        out.draw(canvas);
        top += heights[2] + INFO_GAP;

        if !chips.is_empty() {
            chip_rows.draw(canvas, view, fonts, INFO.left, top + CHIPS_MARGIN);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_other_state_is_the_menu() {
        let card = |state: &str| -> LiveCard {
            serde_json::from_str(&format!(r#"{{"state":"{state}","playerName":"x"}}"#)).unwrap()
        };
        assert_eq!(card("playing").state, LiveState::Playing);
        assert_eq!(card("offline").state, LiveState::Offline);
        assert_eq!(card("menu").state, LiveState::Menu);
        assert_eq!(card("Playing").state, LiveState::Menu);
        assert_eq!(card("streaming").state, LiveState::Menu);
        assert_eq!(card("playing").saturation, 1.0);
    }
}
