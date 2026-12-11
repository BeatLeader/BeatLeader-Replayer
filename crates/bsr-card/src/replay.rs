//! The replay card (beatleader-server docs/replay-preview-v2.html): the player over their avatar, the accuracy, rank
//! and pp, the full combo, modifiers and context and the song, under the difficulty tab.

use tiny_skia::Pixmap;

use crate::fonts::{Family, FontSet};
use crate::images;
use crate::layout::{self as l, Area, Colors, View};
use crate::overlay;
use crate::paint::{
    self, baseline_px, fixed2, Chip, ChipFill, ChipIcon, Picture, Tab, TabIcon, Text, CHIP,
};
use crate::render::{draw_body, Images};
use crate::score::Card;
use crate::text::{self, Clamped, Line};

const SABER_ANGLE_DEG: f32 = -86.0;
const FULL_COMBO: &str = "FC";

impl Card {
    pub fn image_urls(&self) -> Vec<&str> {
        [
            self.cover_url.as_deref(),
            self.avatar_url.as_deref(),
            self.effect.as_ref().map(|effect| effect.url.as_str()),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    fn tab_text(&self) -> String {
        match self.stars {
            Some(stars) => format!("{} {}", self.difficulty, fixed2(stars)),
            None => self.difficulty.clone(),
        }
    }

    pub fn texts(&self) -> Vec<(String, Family)> {
        let mut texts = vec![
            (self.player_name.clone(), Family::Text),
            (self.song_name.clone(), Family::Text),
            (self.tab_text(), Family::Tab),
            (accuracy_text(self), Family::Numbers),
        ];
        texts.push((FULL_COMBO.to_owned(), Family::Text));
        texts.extend(
            self.modifiers
                .iter()
                .map(|modifier| (modifier.clone(), Family::Text)),
        );
        texts.extend(
            self.context
                .map(|context| (context.to_owned(), Family::Text)),
        );
        texts
    }

    pub(crate) fn draw(&self, canvas: &mut Pixmap, view: &View, fonts: &FontSet, images: &Images) {
        let icon = bsr_shell_play::preview::characteristic_icon(&self.characteristic)
            .unwrap_or("standard");
        let tab = Tab::new(
            fonts,
            TabIcon::Characteristic(icon),
            &self.tab_text(),
            self.stars.is_some(),
        );
        draw_body(
            canvas,
            view,
            fonts,
            images.get(self.cover_url.as_deref()),
            &Colors {
                sabers: (self.left_color, self.right_color),
                saber_angle_deg: SABER_ANGLE_DEG,
                diff: Some(self.difficulty_color),
            },
            &tab,
            overlay::logo(view),
        );

        let avatar = images
            .get(self.avatar_url.as_deref())
            .and_then(images::decode);
        Picture::new(view, l::AVATAR, l::AVATAR.width / 2.0).draw(
            canvas,
            avatar,
            Some(&l::AVATAR_SHADOW),
        );
        if let (Some(effect), Some(bytes)) = (
            &self.effect,
            images.get(self.effect.as_ref().map(|effect| effect.url.as_str())),
        ) {
            paint::draw_effect(canvas, view, bytes, effect.hue_degrees, effect.saturation);
        }
        for text in [
            name(&self.player_name, fonts, view, Family::Text),
            accuracy(self, fonts, view),
            rank(self, fonts, view),
        ] {
            text.draw(canvas);
        }
        let full_combo = self
            .full_combo
            .then(|| Chip::new(fonts, &CHIP, ChipFill::Gold, None, FULL_COMBO, false));
        let chips: Vec<Chip> =
            full_combo
                .into_iter()
                .chain(self.modifiers.iter().map(|modifier| {
                    Chip::new(fonts, &CHIP, ChipFill::Frost, None, modifier, false)
                }))
                .chain(self.context.map(|context| {
                    Chip::new(
                        fonts,
                        &CHIP,
                        ChipFill::Dark,
                        Some(ChipIcon::Podium),
                        context,
                        false,
                    )
                }))
                .collect();
        paint::draw_chip_rows(
            canvas,
            view,
            fonts,
            &chips,
            (l::CHIPS_LEFT, l::CHIPS_TOP, l::CHIPS_WIDTH),
            l::CHIPS_GAP,
        );
        song(&self.song_name, fonts, view).draw(canvas);
    }
}

fn accuracy_text(card: &Card) -> String {
    format!(
        "{}% #{} \u{2022} {}pp",
        fixed2(card.accuracy * 100.0),
        card.rank,
        fixed2(card.pp)
    )
}

/// The name over the left picture (`.text.name`): as large as fits, else cut with an ellipsis.
pub fn name<'a>(text: &str, fonts: &'a FontSet, view: &View, family: Family) -> Text<'a> {
    let area = l::NAME;
    let width = fonts.shape(text, family).width;
    let (size, fits) = text::fit_size(width, area.width, l::NAME_SIZES);
    let line = text::ellipsized(fonts, text, family, size, area.width);
    let box_width = if fits { line.width() } else { area.width };
    let line_height = l::NAME_LINE * size;
    let top = area.top + (area.height - line_height) / 2.0;
    let mut out = Text::new(fonts, view, &l::TEXT_SHADOWS);
    out.push(
        &line,
        area.center_x() - box_width / 2.0,
        baseline_px(fonts, view, family, size, top, line_height, 0.0),
        1.0,
    );
    out
}

fn accuracy<'a>(card: &Card, fonts: &'a FontSet, view: &View) -> Text<'a> {
    let area = l::ACCURACY;
    let shaped = fonts.shape(
        &format!("{}%", fixed2(card.accuracy * 100.0)),
        Family::Numbers,
    );
    let (size, _) = text::fit_size(shaped.width, area.width, l::ACCURACY_SIZES);
    let line = Line { shaped, size };
    let mut text = Text::new(fonts, view, &l::TEXT_SHADOWS);
    text.push(
        &line,
        area.center_x() - line.width() / 2.0,
        baseline_px(
            fonts,
            view,
            Family::Numbers,
            size,
            area.top + (area.height - size) / 2.0,
            size,
            l::NUMBER_NUDGE_EM,
        ),
        1.0,
    );
    text
}

/// "#rank • pp" with a smaller, fainter "pp" (a flex row aligned on the baseline), or "#rank" alone without pp.
fn rank<'a>(card: &Card, fonts: &'a FontSet, view: &View) -> Text<'a> {
    let area = l::RANK;
    let shape = |text: &str| fonts.shape(text, Family::Numbers);
    let rank = shape(&format!("#{}", card.rank));
    let pp = (card.pp > 0.0).then(|| (shape("\u{2022}"), shape(&fixed2(card.pp)), shape("pp")));
    // widths in ems of the row's font size
    let width = rank.width
        + pp.as_ref().map_or(0.0, |(sep, number, unit)| {
            2.0 * l::SEP_MARGIN_EM
                + sep.width
                + number.width
                + l::UNIT_SCALE * (l::UNIT_MARGIN_EM + unit.width)
        });
    let (size, _) = text::fit_size(width, area.width, l::RANK_SIZES);
    let unit_size = l::UNIT_SCALE * size;
    let baseline = numbers_baseline(fonts, view, area, size, pp.is_some().then_some(unit_size));

    let mut text = Text::new(fonts, view, &l::TEXT_SHADOWS);
    let mut x = area.center_x() - width * size / 2.0;
    let rank = Line { shaped: rank, size };
    text.push(&rank, x, baseline, 1.0);
    x += rank.width();
    if let Some((sep, number, unit)) = pp {
        x += l::SEP_MARGIN_EM * size;
        let sep = Line { shaped: sep, size };
        text.push(&sep, x, baseline, l::SEP_OPACITY);
        x += sep.width() + l::SEP_MARGIN_EM * size;
        let number = Line {
            shaped: number,
            size,
        };
        text.push(&number, x, baseline, 1.0);
        x += number.width() + l::UNIT_MARGIN_EM * unit_size;
        let unit = Line {
            shaped: unit,
            size: unit_size,
        };
        text.push(&unit, x, baseline, l::UNIT_OPACITY);
    }
    text
}

/// The baseline (device px) of Teko numbers at `size` with smaller units at `unit_size` on the same baseline, their
/// line boxes (line-height 1) together centred in `area`'s height and moved down by the Teko nudge.
pub fn numbers_baseline(
    fonts: &FontSet,
    view: &View,
    area: Area,
    size: f32,
    unit_size: Option<f32>,
) -> f32 {
    let size_px = view.px(size);
    let above = fonts.baseline(Family::Numbers, size_px, size_px);
    let (ascent, descent) = match unit_size {
        Some(unit_size) => {
            let unit_px = view.px(unit_size);
            let unit_above = fonts.baseline(Family::Numbers, unit_px, unit_px);
            (
                above.max(unit_above),
                (size_px - above).max(unit_px - unit_above),
            )
        }
        None => (above, size_px - above),
    };
    let top = view.px(area.top) + (view.px(area.height) - (ascent + descent)) / 2.0;
    (top + ascent + l::NUMBER_NUDGE_EM * size_px).round()
}

/// The song's name along the bottom (`.text.song`): one line as large as fits, else two smaller lines.
fn song<'a>(song_name: &str, fonts: &'a FontSet, view: &View) -> Text<'a> {
    bottom_line(
        fonts,
        view,
        BottomLine {
            text: song_name,
            sub: None,
            family: Family::Text,
            sizes: l::SONG_SIZES,
            two_lines: l::SONG_TWO_LINES,
            opacity: 1.0,
        },
    )
}

/// What the song's slot along the bottom shows: a text and an optional smaller, fainter one after it.
pub struct BottomLine<'s> {
    pub text: &'s str,
    pub sub: Option<&'s str>,
    pub family: Family,
    /// One line from the first size down to the second, else two lines at `two_lines`.
    pub sizes: (f32, f32),
    pub two_lines: f32,
    pub opacity: f32,
}

/// The kit's `.song .sub`: 0.62em, after a 0.3em margin, at 0.72.
const SUB_SCALE: f32 = 0.62;
const SUB_MARGIN_EM: f32 = 0.3;
const SUB_OPACITY: f32 = 0.72;

/// The slot's text centred in its area (the page's fitLines()); with two lines, the sub follows the text where there
/// is room left on its last line.
pub fn bottom_line<'a>(fonts: &'a FontSet, view: &View, slot: BottomLine) -> Text<'a> {
    let area = l::SONG;
    let family = slot.family;
    let shaped = fonts.shape(slot.text, family);
    let sub = slot
        .sub
        .filter(|sub| !sub.is_empty())
        .map(|sub| fonts.shape(sub, family));
    // the sub's width and margin in ems of the text's size
    let sub_em = sub
        .as_ref()
        .map_or(0.0, |sub| SUB_SCALE * (SUB_MARGIN_EM + sub.width));
    let (size, fits) = text::fit_size(shaped.width + sub_em, l::SONG_FIT_WIDTH, slot.sizes);
    let (clamped, size) = if fits {
        let lines = vec![Line { shaped, size }];
        (
            Clamped {
                lines,
                ellipsis: 0.0,
            },
            size,
        )
    } else {
        let size = slot.two_lines;
        (
            text::clamped(fonts, slot.text, family, size, area.width),
            size,
        )
    };
    let lines = &clamped.lines;
    let sub_size = SUB_SCALE * size;
    let sub_line = sub.map(|shaped| Line {
        shaped,
        size: sub_size,
    });
    let sub_gap = SUB_MARGIN_EM * sub_size;
    // two lines: the sub where it fits after the last one, else cut to the room left
    let (sub_line, sub_on) = match sub_line {
        Some(sub) if !fits => {
            let last = lines.last().map_or(0.0, Line::width);
            let room = area.width - last - sub_gap;
            let text = slot.sub.unwrap_or_default();
            let sub = if sub.width() <= room {
                Some(sub)
            } else if room > 2.0 * sub_size {
                Some(text::ellipsized(fonts, text, family, sub_size, room))
            } else {
                None
            };
            (sub, lines.len() - 1)
        }
        other => (other, 0),
    };
    let line_height = l::SONG_LINE * size;
    let top = area.top + (area.height - line_height * lines.len() as f32) / 2.0;
    let mut out = Text::new(fonts, view, &l::TEXT_SHADOWS);
    for (i, line) in lines.iter().enumerate() {
        let line_top = top + i as f32 * line_height;
        let extra = match &sub_line {
            Some(sub) if i == sub_on => sub_gap + sub.width(),
            _ => 0.0,
        };
        let x = area.center_x() - (clamped.align_width(i) + extra) / 2.0;
        let baseline = baseline_px(fonts, view, family, size, line_top, line_height, 0.0);
        out.push(line, x, baseline, slot.opacity);
        if let Some(sub) = sub_line.as_ref().filter(|_| i == sub_on) {
            out.push(
                sub,
                x + line.width() + sub_gap,
                baseline,
                slot.opacity * SUB_OPACITY,
            );
        }
    }
    out
}
