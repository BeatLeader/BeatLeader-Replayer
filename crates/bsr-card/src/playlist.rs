//! The playlist card (beatleader-server docs/playlist-preview-v2.html), for player links with ?playlist=: the title and
//! owner, up to five entries with the opened replay first and highlighted, the last one fading under "+N more", the
//! count in the tab, v1's kaleidoscope of the logo's chevrons behind.

use serde::Deserialize;
use tiny_skia::{Color, Pixmap, Rect};

use crate::fonts::{Family, FontSet};
use crate::images;
use crate::kit;
use crate::layout::{self as l, Area, Colors, Shadow, View};
use crate::overlay;
use crate::paint::{self, baseline_px, rounded_rect_coverage, Picture, Tab, TabIcon, Text};
use crate::raster::{self, to_byte, Soft};
use crate::render::{draw_body, Images};
use crate::score::null_as_default;
use crate::score::{Rgb, DEFAULT_LEFT_COLOR, DEFAULT_RIGHT_COLOR};
use crate::shapes::{self, Icon};
use crate::text::{self, Line};

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistCard {
    /// The playlist's id or guid: seeds the kaleidoscope.
    #[serde(deserialize_with = "id_text")]
    pub id: String,
    pub title: String,
    #[serde(default, deserialize_with = "null_as_default")]
    pub owner: String,
    /// "maps" or "replays".
    #[serde(rename = "type", default)]
    pub kind: String,
    /// The entries the rows stand for.
    pub total: u64,
    /// The playlist's cover: the picture by the title, and the background (else the first entry's cover).
    #[serde(default)]
    pub cover: Option<String>,
    /// The owner's saber colours.
    #[serde(default)]
    pub left: Option<String>,
    #[serde(default)]
    pub right: Option<String>,
    pub rows: Vec<PlaylistRow>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistRow {
    /// The song (maps) or the player (replays).
    pub title: String,
    /// The mapper (maps) or the song (replays).
    #[serde(default)]
    pub sub: Option<String>,
    #[serde(default)]
    pub cover: Option<String>,
    /// Difficulties' game names, the first three shown as badges.
    #[serde(default, deserialize_with = "null_as_default")]
    pub diffs: Vec<String>,
    /// Their characteristic, when not Standard.
    #[serde(default)]
    pub mode: Option<String>,
    /// The accuracy of a replay.
    #[serde(default)]
    pub value: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    pub selected: bool,
}

fn id_text<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Id {
        Text(String),
        Number(u64),
    }
    Ok(match Id::deserialize(deserializer)? {
        Id::Text(text) => text,
        Id::Number(number) => number.to_string(),
    })
}

const MAX_ROWS: usize = 5;

/// `.pl-head`: the playlist's picture and its title and owner beside it.
const HEAD: (f32, f32) = (14.0, 14.0);
const THUMB: f32 = 44.0;
const THUMB_RADIUS: f32 = 10.0;
const THUMB_SHADOW: Shadow = Shadow {
    y: 4.0,
    blur: 12.0,
    alpha: 0.45,
};
const THUMB_ICON: f32 = 0.55;
const HEAD_GAP: f32 = 10.0;
/// Room left for the titles: the tab and a 12 px gap before it.
const TITLE_END_GAP: f32 = 12.0;
const TITLE_SIZES: (f32, f32) = (24.0, 14.0);
const TITLE_LINE: f32 = 1.05;
const TITLES_GAP: f32 = 3.0;
const BY_TEXT: f32 = 12.0;
const BY_OPACITY: f32 = 0.7;

/// `.pl-rows`: a column centred in this area.
const ROWS: Area = Area {
    left: 14.0,
    top: 66.0,
    width: 484.0,
    height: 188.0,
};
const ROW_HEIGHT: f32 = 32.0;
const ROW_GAP: f32 = 5.0;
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
const ROW_COVER: f32 = ROW_HEIGHT - 8.0;
const ROW_COVER_RADIUS: f32 = 6.0;
const ROW_TITLE: f32 = 14.0;
/// `max-width: 58%` of the row's content box.
const ROW_TITLE_MAX: f32 = 0.58;
const ROW_SUB: f32 = 12.0;
const ROW_SUB_OPACITY: f32 = 0.62;
const ROW_SUB_SELECTED_OPACITY: f32 = 0.85;
const ROW_SUB_NUDGE: f32 = 1.0;
const ROW_VALUE: f32 = 22.0;

const BADGE_HEIGHT: f32 = 17.0;
const BADGE_PAD: f32 = 5.0;
const BADGE_RADIUS: f32 = 5.0;
const BADGE_TEXT: f32 = 10.0;
const BADGE_TRACKING_EM: f32 = 0.03;
const BADGE_GAP: f32 = 3.0;
const BADGE_FILL: f32 = 0.85;
const BADGE_MORE: (Rgb, f32) = (Rgb(110, 110, 120), 0.8);

/// The last row under "+N more": blurred, fading out downwards, faint.
const FADE_OPACITY: f32 = 0.45;
const FADE_BLUR: f32 = 1.4;
const MORE_TEXT: f32 = 14.0;
const MORE_NUMBER_SCALE: f32 = 1.5;
const MORE_GAP_EM: f32 = 0.3;
const MORE_SHADOWS: [Shadow; 2] = [
    Shadow {
        y: 1.0,
        blur: 2.0,
        alpha: 0.5,
    },
    Shadow {
        y: 2.0,
        blur: 10.0,
        alpha: 0.4,
    },
];

impl PlaylistCard {
    fn colors(&self) -> (Rgb, Rgb) {
        let parse = |color: &Option<String>, default| {
            color.as_deref().and_then(Rgb::parse_hex).unwrap_or(default)
        };
        (
            parse(&self.left, DEFAULT_LEFT_COLOR),
            parse(&self.right, DEFAULT_RIGHT_COLOR),
        )
    }

    /// v1's background: the playlist's cover, else the first entry's.
    fn background(&self) -> Option<&str> {
        self.cover
            .as_deref()
            .or_else(|| self.rows.iter().find_map(|row| row.cover.as_deref()))
    }

    fn shown(&self) -> &[PlaylistRow] {
        &self.rows[..self.rows.len().min(MAX_ROWS)]
    }

    fn faded(&self) -> bool {
        let shown = self.shown().len() as u64;
        self.total > shown && shown > 0
    }

    fn more_count(&self) -> String {
        format!("+{}", self.total + 1 - self.shown().len() as u64)
    }

    fn tab_text(&self) -> String {
        let one = self.total == 1;
        let kind = match (self.kind == "replays", one) {
            (true, true) => "replay",
            (true, false) => "replays",
            (false, true) => "map",
            (false, false) => "maps",
        };
        format!("{} {kind}", self.total)
    }

    pub fn image_urls(&self) -> Vec<&str> {
        self.background()
            .into_iter()
            .chain(self.cover.as_deref())
            .chain(self.shown().iter().filter_map(|row| row.cover.as_deref()))
            .collect()
    }

    fn by_line(&self) -> Option<String> {
        (!self.owner.is_empty()).then(|| format!("by {}", self.owner))
    }

    pub fn texts(&self) -> Vec<(String, Family)> {
        let mut texts = vec![
            (self.tab_text(), Family::Tab),
            (self.title.clone(), Family::Text),
            (self.more_count() + "0123456789", Family::Numbers),
            ("more".to_owned(), Family::Text),
        ];
        texts.extend(self.by_line().map(|by| (by, Family::Bold)));
        for row in self.shown() {
            texts.push((row.title.clone(), Family::Text));
            texts.extend(row.sub.clone().map(|sub| (sub, Family::SemiBold)));
            texts.extend(
                badges(row)
                    .into_iter()
                    .map(|(text, _)| (text, Family::Text)),
            );
            texts.extend(row.value.clone().map(|value| (value, Family::Numbers)));
        }
        texts
    }

    pub(crate) fn draw(&self, canvas: &mut Pixmap, view: &View, fonts: &FontSet, images: &Images) {
        let tab = Tab::new(fonts, TabIcon::Shape(Icon::List), &self.tab_text(), false);
        let colors = self.colors();
        draw_body(
            canvas,
            view,
            fonts,
            images.get(self.background()),
            &Colors::kit(colors),
            &tab,
            overlay::kaleidoscope(view, &self.id),
        );
        self.draw_head(canvas, view, fonts, images, colors, tab.notch_width());
        self.draw_rows(canvas, view, fonts, images, colors);
    }

    fn draw_head(
        &self,
        canvas: &mut Pixmap,
        view: &View,
        fonts: &FontSet,
        images: &Images,
        (left, right): (Rgb, Rgb),
        tab_width: f32,
    ) {
        let thumb = Area {
            left: HEAD.0,
            top: HEAD.1,
            width: THUMB,
            height: THUMB,
        };
        match self.cover.as_deref() {
            Some(url) => Picture::new(view, thumb, THUMB_RADIUS).draw(
                canvas,
                images.get(Some(url)).and_then(images::decode),
                Some(&THUMB_SHADOW),
            ),
            None => {
                // a div in the saber gradient with the list icon
                let Some(rect) = paint::css_rect(view, thumb.left, thumb.top, THUMB, THUMB) else {
                    return;
                };
                let radius = view.px(THUMB_RADIUS);
                if let Some(shape) = shapes::rounded_rect(rect, radius) {
                    shade_outside(canvas, view, &shape, rect, radius, &THUMB_SHADOW);
                }
                fill_gradient(canvas, rect, radius, 45.0, [left, right], 1.0);
                let size = THUMB * THUMB_ICON;
                if let Some(icon) = shapes::icon(
                    Icon::List,
                    view.px(thumb.left + (THUMB - size) / 2.0),
                    view.px(thumb.top + (THUMB - size) / 2.0),
                    view.px(size),
                ) {
                    paint::fill(canvas, &icon, Color::WHITE);
                }
            }
        }

        let room = l::WIDTH - tab_width - HEAD.0 - TITLE_END_GAP - THUMB - HEAD_GAP;
        let left_edge = HEAD.0 + THUMB + HEAD_GAP;
        let shaped = fonts.shape(&self.title, Family::Text);
        let (size, _) = text::fit_size(shaped.width, room, TITLE_SIZES);
        let title = text::ellipsized(fonts, &self.title, Family::Text, size, room);
        let by_line = l::LINE * BY_TEXT;
        let by_text = self.by_line();
        let by_height = by_text.as_ref().map_or(0.0, |_| TITLES_GAP + by_line);
        let height = TITLE_LINE * size + by_height;
        let top = HEAD.1 + (THUMB - height) / 2.0;
        let mut out = Text::new(fonts, view, &l::TEXT_SHADOWS);
        out.push(
            &title,
            left_edge,
            baseline_px(fonts, view, Family::Text, size, top, TITLE_LINE * size, 0.0),
            1.0,
        );
        if let Some(by_text) = by_text {
            let by = text::ellipsized(fonts, &by_text, Family::Bold, BY_TEXT, room);
            let by_top = top + TITLE_LINE * size + TITLES_GAP;
            out.push(
                &by,
                left_edge,
                baseline_px(fonts, view, Family::Bold, BY_TEXT, by_top, by_line, 0.0),
                BY_OPACITY,
            );
        }
        out.draw(canvas);
    }

    fn draw_rows(
        &self,
        canvas: &mut Pixmap,
        view: &View,
        fonts: &FontSet,
        images: &Images,
        colors: (Rgb, Rgb),
    ) {
        let shown = self.shown();
        if shown.is_empty() {
            return;
        }
        // the accuracy as a column: every value as wide as the widest (scrollWidth, whole px)
        let value_width = shown
            .iter()
            .filter_map(|row| row.value.as_deref())
            .map(|value| (fonts.shape(value, Family::Numbers).width * ROW_VALUE).round())
            .fold(0.0, f32::max);
        let total = shown.len() as f32 * ROW_HEIGHT + (shown.len() - 1) as f32 * ROW_GAP;
        let mut top = ROWS.top + (ROWS.height - total) / 2.0;
        let faded = self.faded();
        for (i, row) in shown.iter().enumerate() {
            let last = faded && i == shown.len() - 1;
            if last {
                let Some(mut layer) = Pixmap::new(canvas.width(), canvas.height()) else {
                    return;
                };
                draw_row(
                    &mut layer,
                    view,
                    fonts,
                    images,
                    row,
                    top,
                    value_width,
                    colors,
                );
                fade(canvas, &layer, view, top);
                self.draw_more(canvas, view, fonts, top);
            } else {
                draw_row(canvas, view, fonts, images, row, top, value_width, colors);
            }
            top += ROW_HEIGHT + ROW_GAP;
        }
    }

    /// `.pl-more`: "+N" in Teko and "more", centred over the faded row.
    fn draw_more(&self, canvas: &mut Pixmap, view: &View, fonts: &FontSet, top: f32) {
        let number_size = MORE_TEXT * MORE_NUMBER_SCALE;
        let number = Line::new(fonts, &self.more_count(), Family::Numbers, number_size);
        let more = Line::new(fonts, "more", Family::Text, MORE_TEXT);
        let gap = MORE_GAP_EM * MORE_TEXT;
        let mut x = ROWS.center_x() - (number.width() + gap + more.width()) / 2.0;
        let mut out = Text::new(fonts, view, &MORE_SHADOWS);
        let number_line = l::LINE * number_size;
        out.push(
            &number,
            x,
            baseline_px(
                fonts,
                view,
                Family::Numbers,
                number_size,
                top + (ROW_HEIGHT - number_line) / 2.0,
                number_line,
                l::NUMBER_NUDGE_EM,
            ),
            1.0,
        );
        x += number.width() + gap;
        let more_line = l::LINE * MORE_TEXT;
        out.push(
            &more,
            x,
            baseline_px(
                fonts,
                view,
                Family::Text,
                MORE_TEXT,
                top + (ROW_HEIGHT - more_line) / 2.0,
                more_line,
                0.0,
            ),
            1.0,
        );
        out.draw(canvas);
    }
}

/// v1's badges: E / N / H / Ex / Ex+ with the mode's short name in front when not Standard, at most three, then "+N".
fn badges(row: &PlaylistRow) -> Vec<(String, (Rgb, f32))> {
    let prefix = kit::mode_prefix(row.mode.as_deref());
    let mut list: Vec<(String, (Rgb, f32))> = row
        .diffs
        .iter()
        .take(3)
        .map(|name| {
            let difficulty = kit::difficulty(name);
            (
                format!("{prefix}{}", difficulty.short),
                (difficulty.color, BADGE_FILL),
            )
        })
        .collect();
    if row.diffs.len() > 3 {
        list.push((format!("+{}", row.diffs.len() - 3), BADGE_MORE));
    }
    list
}

/// One row (`.pl-row`, a flex row): its background, cover, title, subtitle, badges and value.
#[allow(clippy::too_many_arguments)]
fn draw_row(
    canvas: &mut Pixmap,
    view: &View,
    fonts: &FontSet,
    images: &Images,
    row: &PlaylistRow,
    top: f32,
    value_width: f32,
    (left, right): (Rgb, Rgb),
) {
    let Some(rect) = paint::css_rect(view, ROWS.left, top, ROWS.width, ROW_HEIGHT) else {
        return;
    };
    let radius = view.px(ROW_RADIUS);
    let Some(shape) = shapes::rounded_rect(rect, radius) else {
        return;
    };
    if row.selected {
        shade_outside(canvas, view, &shape, rect, radius, &SELECTED_SHADOW);
        fill_gradient(canvas, rect, radius, 90.0, [left, right], SELECTED_MIX);
    } else {
        paint::fill(canvas, &shape, paint::rgba(ROW_SHADE_COLOR, ROW_SHADE));
    }

    // the flex items' widths: the title shrinks first (the subtitle's basis is 0), the subtitle takes what is left
    let inner = ROWS.width - ROW_PAD_LEFT - ROW_PAD_RIGHT;
    let badges: Vec<(Line, (Rgb, f32), f32)> = badges(row)
        .into_iter()
        .map(|(text, fill)| {
            let line = Line {
                shaped: fonts.shape(&text, Family::Text).spaced(BADGE_TRACKING_EM),
                size: BADGE_TEXT,
            };
            let width = 2.0 * BADGE_PAD + line.width();
            (line, fill, width)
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
    let fixed = if has_cover { ROW_COVER } else { 0.0 }
        + badges_width
        + if row.value.is_some() {
            value_width
        } else {
            0.0
        }
        + gaps;
    let title_content = fonts.shape(&row.title, Family::Text).width * ROW_TITLE;
    let title_basis = title_content.min(ROW_TITLE_MAX * inner);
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
            top: top + (ROW_HEIGHT - ROW_COVER) / 2.0,
            width: ROW_COVER,
            height: ROW_COVER,
        };
        Picture::new(view, area, ROW_COVER_RADIUS).draw(
            canvas,
            images.get(Some(url)).and_then(images::decode),
            None,
        );
        x += ROW_COVER + ROW_ITEM_GAP;
    }
    let mut out = Text::new(fonts, view, &[]);
    let title = text::ellipsized(fonts, &row.title, Family::Text, ROW_TITLE, title_width);
    let title_line = l::LINE * ROW_TITLE;
    out.push(
        &title,
        x,
        baseline_px(
            fonts,
            view,
            Family::Text,
            ROW_TITLE,
            top + (ROW_HEIGHT - title_line) / 2.0,
            title_line,
            0.0,
        ),
        1.0,
    );
    x += title_width + ROW_ITEM_GAP;
    if let Some(sub) = row.sub.as_deref().filter(|_| has_sub) {
        let sub_line_height = l::LINE * ROW_SUB;
        let line = text::ellipsized(fonts, sub, Family::SemiBold, ROW_SUB, sub_width);
        out.push(
            &line,
            x,
            baseline_px(
                fonts,
                view,
                Family::SemiBold,
                ROW_SUB,
                top + (ROW_HEIGHT - sub_line_height) / 2.0 + ROW_SUB_NUDGE,
                sub_line_height,
                0.0,
            ),
            if row.selected {
                ROW_SUB_SELECTED_OPACITY
            } else {
                ROW_SUB_OPACITY
            },
        );
        x += sub_width + ROW_ITEM_GAP;
    }
    out.draw(canvas);

    let badge_top = top + (ROW_HEIGHT - BADGE_HEIGHT) / 2.0;
    for (line, (color, alpha), width) in &badges {
        if let Some(badge) = paint::css_rect(view, x, badge_top, *width, BADGE_HEIGHT)
            .and_then(|rect| shapes::rounded_rect(rect, view.px(BADGE_RADIUS)))
        {
            paint::fill(canvas, &badge, paint::rgba(*color, *alpha));
        }
        let text_line = l::LINE * BADGE_TEXT;
        let mut label = Text::new(fonts, view, &[]);
        label.push(
            line,
            x + BADGE_PAD,
            baseline_px(
                fonts,
                view,
                Family::Text,
                BADGE_TEXT,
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
        let line = Line::new(fonts, value, Family::Numbers, ROW_VALUE);
        let mut out = Text::new(fonts, view, &[]);
        out.push(
            &line,
            x + value_width - line.width(),
            baseline_px(
                fonts,
                view,
                Family::Numbers,
                ROW_VALUE,
                top + (ROW_HEIGHT - ROW_VALUE) / 2.0,
                ROW_VALUE,
                l::NUMBER_NUDGE_EM,
            ),
            1.0,
        );
        out.draw(canvas);
    }
}

/// A box shadow of `shape` (device px), outside it only.
fn shade_outside(
    canvas: &mut Pixmap,
    view: &View,
    shape: &tiny_skia::Path,
    rect: Rect,
    radius: f32,
    shadow: &Shadow,
) {
    let sigma = view.px(shadow.blur / 2.0);
    let mut soft = Soft::new(rect, sigma, 2);
    soft.add(shape, 1.0);
    soft.blur(sigma);
    let width = canvas.width() as usize;
    soft.shade(
        canvas.data_mut(),
        width,
        view.px(shadow.y),
        shadow.alpha,
        |x, y| 1.0 - rounded_rect_coverage(rect, radius, x, y),
    );
}

/// A CSS `linear-gradient(angle, from, to)` with both colours at `alpha`, in a rounded rectangle (device px).
fn fill_gradient(
    canvas: &mut Pixmap,
    rect: Rect,
    radius: f32,
    angle_deg: f32,
    [from, to]: [Rgb; 2],
    alpha: f32,
) {
    let (sin, cos) = angle_deg.to_radians().sin_cos();
    let length = rect.width() * sin.abs() + rect.height() * cos.abs();
    let (center_x, center_y) = (
        rect.left() + rect.width() / 2.0,
        rect.top() + rect.height() / 2.0,
    );
    let start = (center_x - sin * length / 2.0, center_y + cos * length / 2.0);
    let direction = (sin / length, -cos / length);
    let (from, to) = (
        [from.0, from.1, from.2].map(f32::from),
        [to.0, to.1, to.2].map(f32::from),
    );
    let width = canvas.width() as usize;
    let height = canvas.height() as usize;
    let Some(bounds) = rect.round_out() else {
        return;
    };
    let pixels = canvas.data_mut();
    let rows = bounds.top().max(0) as usize..(bounds.bottom().max(0) as usize).min(height);
    let columns = bounds.left().max(0) as usize..(bounds.right().max(0) as usize).min(width);
    for y in rows {
        for x in columns.clone() {
            let coverage = rounded_rect_coverage(rect, radius, x, y);
            if coverage <= 0.0 {
                continue;
            }
            let (px, py) = (x as f32 + 0.5 - start.0, y as f32 + 0.5 - start.1);
            let t = (px * direction.0 * length + py * direction.1 * length) / length;
            let t = t.clamp(0.0, 1.0);
            let amount = alpha * coverage;
            let pixel = &mut pixels[(y * width + x) * 4..][..4];
            for c in 0..3 {
                let value = from[c] + (to[c] - from[c]) * t;
                let current = f32::from(pixel[c]);
                pixel[c] = to_byte(current + (value - current) * amount);
            }
            pixel[3] = to_byte(f32::from(pixel[3]) + (255.0 - f32::from(pixel[3])) * amount);
        }
    }
}

/// The faded row (drawn alone on `layer`): `filter: blur()`, then `mask-image: linear-gradient(#000, transparent)` over
/// its box (nothing outside it), then `opacity`, onto the canvas.
fn fade(canvas: &mut Pixmap, layer: &Pixmap, view: &View, top: f32) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_servers_nulls() {
        let card: PlaylistCard = serde_json::from_str(
            r#"{"id":52,"title":"Electronics","owner":null,"type":"maps","total":50,"cover":null,
            "left":null,"right":null,"rows":[{"title":"Song","sub":null,"cover":null,"diffs":[],
            "mode":null,"value":null,"selected":false}]}"#,
        )
        .unwrap();
        assert_eq!((card.id.as_str(), card.owner.as_str()), ("52", ""));
        assert!(card
            .texts()
            .iter()
            .all(|(text, _)| !text.starts_with("by ")));
    }
}
