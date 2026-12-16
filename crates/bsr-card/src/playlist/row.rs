//! A playlist row: its background, cover, title, subtitle, badges and value.

use tiny_skia::Pixmap;

use super::{PlaylistRow, ROWS, ROW_HEIGHT};
use crate::colors::Rgb;
use crate::fonts::{Family, FontSet};
use crate::images;
use crate::kit;
use crate::layout::{self, Area, Shadow, View};
use crate::paint::{self, baseline_px, Picture, RoundedRect, Text};
use crate::preview::Images;
use crate::raster::{self, to_byte};
use crate::shapes;
use crate::text::{self, Line};

const ROW_RADIUS: f32 = 9.0;
const ROW_SHADE: f32 = 0.34;
const ROW_SHADE_COLOR: Rgb = Rgb(8, 4, 16);
const ROW_PAD_LEFT: f32 = 4.0;
const ROW_PAD_RIGHT: f32 = 10.0;
const ROW_ITEM_GAP: f32 = 8.0;
const SELECTED_MIX: f32 = 0.7;
const SELECTED_SHADOW: Shadow = Shadow {
    y: 3.0,
    blur: 12.0,
    alpha: 0.3,
};
const COVER: f32 = ROW_HEIGHT - 8.0;
const COVER_RADIUS: f32 = 6.0;
const TITLE_SIZE: f32 = 14.0;
/// At most 58 % of the row's content box.
const TITLE_MAX: f32 = 0.58;
const SUB_SIZE: f32 = 12.0;
const SUB_OPACITY: f32 = 0.62;
const SUB_SELECTED_OPACITY: f32 = 0.85;
const SUB_NUDGE: f32 = 1.0;
const VALUE_SIZE: f32 = 22.0;

const BADGE_HEIGHT: f32 = 17.0;
const BADGE_PAD: f32 = 5.0;
const BADGE_RADIUS: f32 = 5.0;
const BADGE_TEXT_SIZE: f32 = 10.0;
const BADGE_TRACKING_EM: f32 = 0.03;
const BADGE_GAP: f32 = 3.0;
const BADGE_FILL: f32 = 0.85;
const BADGE_MORE_COLOR: Rgb = Rgb(110, 110, 120);
const BADGE_MORE_ALPHA: f32 = 0.8;
/// More badges than these: "+N" instead.
const MAX_BADGES: usize = 3;

/// The last row under "+N more": blurred, fading out downwards, faint.
const FADE_OPACITY: f32 = 0.45;
const FADE_BLUR: f32 = 1.4;

pub(super) struct Badge {
    pub(super) label: String,
    color: Rgb,
    alpha: f32,
}

/// E / N / H / Ex / Ex+ with the mode's short name in front when not Standard, at most three, then "+N".
pub(super) fn badges(row: &PlaylistRow) -> Vec<Badge> {
    let prefix = kit::mode_prefix(row.mode.as_deref());
    let mut list: Vec<Badge> = row
        .difficulties
        .iter()
        .take(MAX_BADGES)
        .map(|name| {
            let difficulty = kit::difficulty(name);
            Badge {
                label: format!("{prefix}{}", difficulty.short),
                color: difficulty.color,
                alpha: BADGE_FILL,
            }
        })
        .collect();
    if row.difficulties.len() > MAX_BADGES {
        list.push(Badge {
            label: format!("+{}", row.difficulties.len() - MAX_BADGES),
            color: BADGE_MORE_COLOR,
            alpha: BADGE_MORE_ALPHA,
        });
    }
    list
}

/// What every row is drawn with.
pub(super) struct Rows<'a> {
    pub(super) view: &'a View,
    pub(super) fonts: &'a FontSet,
    pub(super) images: &'a Images<'a>,
    /// The values as a column: each as wide as the widest.
    pub(super) value_width: f32,
    pub(super) colors: (Rgb, Rgb),
}

impl Rows<'_> {
    /// The widest value's width (whole px).
    pub(super) fn value_width(fonts: &FontSet, rows: &[PlaylistRow]) -> f32 {
        rows.iter()
            .filter_map(|row| row.value.as_deref())
            .map(|value| (fonts.shape(value, Family::Numbers).width * VALUE_SIZE).round())
            .fold(0.0, f32::max)
    }

    pub(super) fn draw(&self, canvas: &mut Pixmap, row: &PlaylistRow, top: f32) {
        let (view, fonts) = (self.view, self.fonts);
        let Some(rect) = paint::css_rect(view, ROWS.left, top, ROWS.width, ROW_HEIGHT) else {
            return;
        };
        let rounded = RoundedRect {
            rect,
            radius: view.px(ROW_RADIUS),
        };
        let Some(shape) = rounded.path() else {
            return;
        };
        if row.selected {
            rounded.shadow(canvas, view, &shape, &SELECTED_SHADOW, 2);
            let (left, right) = self.colors;
            rounded.fill_gradient(canvas, 90.0, [left, right], SELECTED_MIX);
        } else {
            paint::fill(canvas, &shape, paint::rgba(ROW_SHADE_COLOR, ROW_SHADE));
        }

        // the title shrinks first, the subtitle takes what is left
        let inner = ROWS.width - ROW_PAD_LEFT - ROW_PAD_RIGHT;
        let badges: Vec<(Line, Badge, f32)> = badges(row)
            .into_iter()
            .map(|badge| {
                let line = Line {
                    shaped: fonts
                        .shape(&badge.label, Family::Text)
                        .spaced(BADGE_TRACKING_EM),
                    size: BADGE_TEXT_SIZE,
                };
                let width = 2.0 * BADGE_PAD + line.width();
                (line, badge, width)
            })
            .collect();
        let badges_width = badges.iter().map(|(_, _, width)| width).sum::<f32>()
            + BADGE_GAP * badges.len().saturating_sub(1) as f32;
        let has_cover = row.cover.is_some();
        let has_sub = row.sub.as_deref().is_some_and(|sub| !sub.is_empty());
        let items = [
            has_cover,
            true,
            has_sub,
            !badges.is_empty(),
            row.value.is_some(),
        ];
        let gaps = ROW_ITEM_GAP * (items.iter().filter(|&&item| item).count() - 1) as f32;
        let fixed = if has_cover { COVER } else { 0.0 }
            + badges_width
            + if row.value.is_some() {
                self.value_width
            } else {
                0.0
            }
            + gaps;
        let title_content = fonts.shape(&row.title, Family::Text).width * TITLE_SIZE;
        let title_basis = title_content.min(TITLE_MAX * inner);
        let free = inner - fixed - title_basis;
        let (title_width, sub_width) = if free >= 0.0 {
            (title_basis, free)
        } else {
            ((title_basis + free).max(0.0), 0.0)
        };

        let mut x = ROWS.left + ROW_PAD_LEFT;
        if let Some(url) = row.cover.as_deref() {
            let area = Area {
                left: x,
                top: top + (ROW_HEIGHT - COVER) / 2.0,
                width: COVER,
                height: COVER,
            };
            Picture::new(view, area, COVER_RADIUS).draw(
                canvas,
                self.images.get(Some(url)).and_then(images::decode),
                None,
            );
            x += COVER + ROW_ITEM_GAP;
        }
        let mut out = Text::new(fonts, view, &[]);
        let title = text::ellipsized(fonts, &row.title, Family::Text, TITLE_SIZE, title_width);
        let title_line = layout::LINE_HEIGHT * TITLE_SIZE;
        out.push(
            &title,
            x,
            baseline_px(
                fonts,
                view,
                Family::Text,
                TITLE_SIZE,
                top + (ROW_HEIGHT - title_line) / 2.0,
                title_line,
                0.0,
            ),
            1.0,
        );
        x += title_width + ROW_ITEM_GAP;
        if let Some(sub) = row.sub.as_deref().filter(|_| has_sub) {
            let sub_line_height = layout::LINE_HEIGHT * SUB_SIZE;
            let line = text::ellipsized(fonts, sub, Family::SemiBold, SUB_SIZE, sub_width);
            out.push(
                &line,
                x,
                baseline_px(
                    fonts,
                    view,
                    Family::SemiBold,
                    SUB_SIZE,
                    top + (ROW_HEIGHT - sub_line_height) / 2.0 + SUB_NUDGE,
                    sub_line_height,
                    0.0,
                ),
                if row.selected {
                    SUB_SELECTED_OPACITY
                } else {
                    SUB_OPACITY
                },
            );
            x += sub_width + ROW_ITEM_GAP;
        }
        out.draw(canvas);

        let badge_top = top + (ROW_HEIGHT - BADGE_HEIGHT) / 2.0;
        for (line, badge, width) in &badges {
            if let Some(shape) = paint::css_rect(view, x, badge_top, *width, BADGE_HEIGHT)
                .and_then(|rect| shapes::rounded_rect(rect, view.px(BADGE_RADIUS)))
            {
                paint::fill(canvas, &shape, paint::rgba(badge.color, badge.alpha));
            }
            let text_line = layout::LINE_HEIGHT * BADGE_TEXT_SIZE;
            let mut label = Text::new(fonts, view, &[]);
            label.push(
                line,
                x + BADGE_PAD,
                baseline_px(
                    fonts,
                    view,
                    Family::Text,
                    BADGE_TEXT_SIZE,
                    badge_top + (BADGE_HEIGHT - text_line) / 2.0,
                    text_line,
                    0.0,
                ),
                1.0,
            );
            label.draw(canvas);
            x += width + BADGE_GAP;
        }
        if !badges.is_empty() {
            x += ROW_ITEM_GAP - BADGE_GAP;
        }
        if let Some(value) = row.value.as_deref() {
            let line = Line::new(fonts, value, Family::Numbers, VALUE_SIZE);
            let mut out = Text::new(fonts, view, &[]);
            out.push(
                &line,
                x + self.value_width - line.width(),
                baseline_px(
                    fonts,
                    view,
                    Family::Numbers,
                    VALUE_SIZE,
                    top + (ROW_HEIGHT - VALUE_SIZE) / 2.0,
                    VALUE_SIZE,
                    layout::NUMBER_NUDGE_EM,
                ),
                1.0,
            );
            out.draw(canvas);
        }
    }
}

/// The faded row (drawn alone on `layer`): blurred, faded out downwards over its box (nothing outside it), then at
/// `opacity`, onto the canvas.
pub(super) fn fade(canvas: &mut Pixmap, layer: &Pixmap, view: &View, top: f32) {
    let sigma = view.px(FADE_BLUR);
    let margin = (3.0 * sigma).ceil() as usize;
    let (width, height) = (canvas.width() as usize, canvas.height() as usize);
    let box_top = view.px(top);
    let box_bottom = view.px(top + ROW_HEIGHT);
    let (box_left, box_right) = (view.px(ROWS.left), view.px(ROWS.left + ROWS.width));
    let y0 = (box_top.floor() as usize).saturating_sub(margin);
    let y1 = (box_bottom.ceil() as usize + margin).min(height);
    let x0 = (box_left.floor() as usize).saturating_sub(margin);
    let x1 = (box_right.ceil() as usize + margin).min(width);
    if y1 <= y0 || x1 <= x0 {
        return;
    }
    let region_width = x1 - x0;
    let source = layer.data();
    let mut region: Vec<u8> = (y0..y1)
        .flat_map(|y| {
            source[(y * width + x0) * 4..(y * width + x1) * 4]
                .iter()
                .copied()
        })
        .collect();
    raster::blur(&mut region, region_width, 4, sigma);
    let pixels = canvas.data_mut();
    for y in y0..y1 {
        // the mask over the box: whole pixels inside it, its gradient at their centres
        let yc = y as f32 + 0.5;
        let inside_y = (yc.min(box_bottom) - (yc - 1.0).max(box_top)).clamp(0.0, 1.0);
        if inside_y <= 0.0 {
            continue;
        }
        let mask = (1.0 - (yc - box_top) / (box_bottom - box_top)).clamp(0.0, 1.0) * inside_y;
        for x in x0..x1 {
            let xc = x as f32 + 0.5;
            let inside_x = (xc.min(box_right) - (xc - 1.0).max(box_left)).clamp(0.0, 1.0);
            let amount = mask * inside_x * FADE_OPACITY;
            if amount <= 0.0 {
                continue;
            }
            let source = &region[((y - y0) * region_width + x - x0) * 4..][..4];
            let keep = 1.0 - f32::from(source[3]) / 255.0 * amount;
            let target = &mut pixels[(y * width + x) * 4..][..4];
            for (target, &source) in target.iter_mut().zip(source) {
                *target = to_byte(f32::from(source) * amount + f32::from(*target) * keep);
            }
        }
    }
}
