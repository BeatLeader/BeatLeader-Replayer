//! The replay card's slots the other cards fill too: the name, a row of numbers, the bottom line.

use crate::fonts::{Family, FontSet};
use crate::layout::{self, Area, View};
use crate::paint::{baseline_px, Text};
use crate::text::{self, Clamped, Line};

const SUB_SCALE: f32 = 0.62;
const SUB_MARGIN_EM: f32 = 0.3;
const SUB_OPACITY: f32 = 0.72;

/// The name over the left picture: as large as fits, else cut with an ellipsis.
pub(crate) fn name<'a>(text: &str, fonts: &'a FontSet, view: &View, family: Family) -> Text<'a> {
    let area = layout::NAME;
    let width = fonts.shape(text, family).width;
    let (size, fits) = text::fit_size(width, area.width, layout::NAME_SIZES);
    let line = text::ellipsized(fonts, text, family, size, area.width);
    let box_width = if fits { line.width() } else { area.width };
    let line_height = layout::NAME_LINE_HEIGHT * size;
    let top = area.top + (area.height - line_height) / 2.0;
    let mut out = Text::new(fonts, view, &layout::TEXT_SHADOWS);
    out.push(
        &line,
        area.center_x() - box_width / 2.0,
        baseline_px(fonts, view, family, size, top, line_height, 0.0),
        1.0,
    );
    out
}

/// The baseline (device px) of Teko numbers at `size` with smaller units at `unit_size` on the same baseline, their
/// line boxes (line-height 1) together centred in `area`'s height and moved down by the Teko nudge.
pub(crate) fn numbers_baseline(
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
    (top + ascent + layout::NUMBER_NUDGE_EM * size_px).round()
}

/// What the bottom line shows: a text and an optional smaller, fainter one after it.
pub(crate) struct BottomLine<'s> {
    pub(crate) text: &'s str,
    pub(crate) sub: Option<&'s str>,
    pub(crate) family: Family,
    /// One line from the first size down to the second, else two lines at `two_line_size`.
    pub(crate) sizes: (f32, f32),
    pub(crate) two_line_size: f32,
    pub(crate) opacity: f32,
}

/// The text centred in the song's area; with two lines, the sub follows the text where there is room left on its last
/// line.
pub(crate) fn bottom_line<'a>(fonts: &'a FontSet, view: &View, slot: BottomLine) -> Text<'a> {
    let area = layout::SONG;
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
    let (size, fits) = text::fit_size(shaped.width + sub_em, layout::SONG_FIT_WIDTH, slot.sizes);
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
        let size = slot.two_line_size;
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
    let (sub_line, sub_after) = match sub_line {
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
    let line_height = layout::SONG_LINE_HEIGHT * size;
    let top = area.top + (area.height - line_height * lines.len() as f32) / 2.0;
    let mut out = Text::new(fonts, view, &layout::TEXT_SHADOWS);
    for (i, line) in lines.iter().enumerate() {
        let line_top = top + i as f32 * line_height;
        let extra = match &sub_line {
            Some(sub) if i == sub_after => sub_gap + sub.width(),
            _ => 0.0,
        };
        let x = area.center_x() - (clamped.align_width(i) + extra) / 2.0;
        let baseline = baseline_px(fonts, view, family, size, line_top, line_height, 0.0);
        out.push(line, x, baseline, slot.opacity);
        if let Some(sub) = sub_line.as_ref().filter(|_| i == sub_after) {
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
