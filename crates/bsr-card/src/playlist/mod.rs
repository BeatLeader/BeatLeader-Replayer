//! The playlist card: the title and owner, up to five entries with the last one fading under "+N more", a kaleidoscope
//! of the logo's chevrons behind.

mod row;

use serde::Deserialize;
use tiny_skia::{Color, Pixmap};

use crate::colors::{Rgb, DEFAULT_LEFT_COLOR, DEFAULT_RIGHT_COLOR};
use crate::fonts::{Family, FontSet};
use crate::images;
use crate::layout::{self, Area, Colors, Shadow, View};
use crate::overlay;
use crate::paint::{self, baseline_px, Picture, RoundedRect, Tab, TabIcon, Text};
use crate::preview::{null_as_default, Images};
use crate::render::draw_body;
use crate::shapes::{self, Icon};
use crate::text::{self, Line};
use row::Rows;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistCard {
    /// The playlist's id or guid: seeds the kaleidoscope.
    #[serde(deserialize_with = "id_text")]
    id: String,
    title: String,
    #[serde(default, deserialize_with = "null_as_default")]
    owner: String,
    #[serde(rename = "type", default)]
    kind: PlaylistKind,
    /// The entries the rows stand for.
    total: u64,
    /// The picture by the title, and the background (else the first entry's cover).
    #[serde(default)]
    cover: Option<String>,
    /// The owner's saber colours.
    #[serde(default)]
    left: Option<String>,
    #[serde(default)]
    right: Option<String>,
    rows: Vec<PlaylistRow>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum PlaylistKind {
    Replays,
    /// Any other kind too.
    #[default]
    #[serde(other)]
    Maps,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlaylistRow {
    /// The song (maps) or the player (replays).
    title: String,
    /// The mapper (maps) or the song (replays).
    #[serde(default)]
    sub: Option<String>,
    #[serde(default)]
    cover: Option<String>,
    /// Game names, the first three shown as badges.
    #[serde(rename = "diffs", default, deserialize_with = "null_as_default")]
    difficulties: Vec<String>,
    /// Their characteristic, when not Standard.
    #[serde(default)]
    mode: Option<String>,
    /// The accuracy of a replay.
    #[serde(default)]
    value: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    selected: bool,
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

/// The playlist's picture, its title and owner beside it.
const THUMB: Area = Area {
    left: 14.0,
    top: 14.0,
    width: 44.0,
    height: 44.0,
};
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
const TITLE_LINE_HEIGHT: f32 = 1.05;
const TITLES_GAP: f32 = 3.0;
const BY_TEXT_SIZE: f32 = 12.0;
const BY_OPACITY: f32 = 0.7;

/// The rows: a column centred in this area.
const ROWS: Area = Area {
    left: 14.0,
    top: 66.0,
    width: 484.0,
    height: 188.0,
};
const ROW_HEIGHT: f32 = 32.0;
const ROW_GAP: f32 = 5.0;

const MORE_TEXT_SIZE: f32 = 14.0;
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
        (
            Rgb::parse_or(self.left.as_deref(), DEFAULT_LEFT_COLOR),
            Rgb::parse_or(self.right.as_deref(), DEFAULT_RIGHT_COLOR),
        )
    }

    /// The playlist's cover, else the first entry's.
    fn background(&self) -> Option<&str> {
        self.cover
            .as_deref()
            .or_else(|| self.rows.iter().find_map(|row| row.cover.as_deref()))
    }

    fn shown(&self) -> &[PlaylistRow] {
        &self.rows[..self.rows.len().min(MAX_ROWS)]
    }

    /// Whether the last shown row fades under "+N more".
    fn faded(&self) -> bool {
        let shown = self.shown().len() as u64;
        self.total > shown && shown > 0
    }

    fn more_count(&self) -> String {
        format!("+{}", self.total + 1 - self.shown().len() as u64)
    }

    fn tab_label(&self) -> String {
        let noun = match (self.kind, self.total == 1) {
            (PlaylistKind::Replays, true) => "replay",
            (PlaylistKind::Replays, false) => "replays",
            (PlaylistKind::Maps, true) => "map",
            (PlaylistKind::Maps, false) => "maps",
        };
        format!("{} {noun}", self.total)
    }

    pub(crate) fn image_urls(&self) -> Vec<&str> {
        self.background()
            .into_iter()
            .chain(self.cover.as_deref())
            .chain(self.shown().iter().filter_map(|row| row.cover.as_deref()))
            .collect()
    }

    fn by_line(&self) -> Option<String> {
        (!self.owner.is_empty()).then(|| format!("by {}", self.owner))
    }

    pub(crate) fn texts(&self) -> Vec<(String, Family)> {
        let mut texts = vec![
            (self.tab_label(), Family::Tab),
            (self.title.clone(), Family::Text),
            (self.more_count() + "0123456789", Family::Numbers),
            ("more".to_owned(), Family::Text),
        ];
        texts.extend(self.by_line().map(|by| (by, Family::Bold)));
        for row in self.shown() {
            texts.push((row.title.clone(), Family::Text));
            texts.extend(row.sub.clone().map(|sub| (sub, Family::SemiBold)));
            texts.extend(
                row::badges(row)
                    .into_iter()
                    .map(|badge| (badge.label, Family::Text)),
            );
            texts.extend(row.value.clone().map(|value| (value, Family::Numbers)));
        }
        texts
    }

    pub(crate) fn draw(&self, canvas: &mut Pixmap, view: &View, fonts: &FontSet, images: &Images) {
        let tab = Tab::new(fonts, TabIcon::Shape(Icon::List), &self.tab_label(), false);
        let colors = self.colors();
        draw_body(
            canvas,
            view,
            fonts,
            images.get(self.background()),
            &Colors::sabers(colors),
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
        match self.cover.as_deref() {
            Some(url) => Picture::new(view, THUMB, THUMB_RADIUS).draw(
                canvas,
                images.get(Some(url)).and_then(images::decode),
                Some(&THUMB_SHADOW),
            ),
            None => {
                // a box in the saber gradient with the list icon
                let Some(rect) =
                    paint::css_rect(view, THUMB.left, THUMB.top, THUMB.width, THUMB.height)
                else {
                    return;
                };
                let rounded = RoundedRect {
                    rect,
                    radius: view.px(THUMB_RADIUS),
                };
                if let Some(shape) = rounded.path() {
                    rounded.shadow(canvas, view, &shape, &THUMB_SHADOW, 2);
                }
                rounded.fill_gradient(canvas, 45.0, [left, right], 1.0);
                let size = THUMB.width * THUMB_ICON;
                if let Some(icon) = shapes::icon(
                    Icon::List,
                    view.px(THUMB.left + (THUMB.width - size) / 2.0),
                    view.px(THUMB.top + (THUMB.height - size) / 2.0),
                    view.px(size),
                ) {
                    paint::fill(canvas, &icon, Color::WHITE);
                }
            }
        }

        let room = layout::WIDTH - tab_width - THUMB.left - TITLE_END_GAP - THUMB.width - HEAD_GAP;
        let left_edge = THUMB.left + THUMB.width + HEAD_GAP;
        let shaped = fonts.shape(&self.title, Family::Text);
        let (size, _) = text::fit_size(shaped.width, room, TITLE_SIZES);
        let title = text::ellipsized(fonts, &self.title, Family::Text, size, room);
        let by_line = layout::LINE_HEIGHT * BY_TEXT_SIZE;
        let by_text = self.by_line();
        let by_height = by_text.as_ref().map_or(0.0, |_| TITLES_GAP + by_line);
        let height = TITLE_LINE_HEIGHT * size + by_height;
        let top = THUMB.top + (THUMB.height - height) / 2.0;
        let mut out = Text::new(fonts, view, &layout::TEXT_SHADOWS);
        out.push(
            &title,
            left_edge,
            baseline_px(
                fonts,
                view,
                Family::Text,
                size,
                top,
                TITLE_LINE_HEIGHT * size,
                0.0,
            ),
            1.0,
        );
        if let Some(by_text) = by_text {
            let by = text::ellipsized(fonts, &by_text, Family::Bold, BY_TEXT_SIZE, room);
            let by_top = top + TITLE_LINE_HEIGHT * size + TITLES_GAP;
            out.push(
                &by,
                left_edge,
                baseline_px(
                    fonts,
                    view,
                    Family::Bold,
                    BY_TEXT_SIZE,
                    by_top,
                    by_line,
                    0.0,
                ),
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
        let rows = Rows {
            view,
            fonts,
            images,
            value_width: Rows::value_width(fonts, shown),
            colors,
        };
        let total = shown.len() as f32 * ROW_HEIGHT + (shown.len() - 1) as f32 * ROW_GAP;
        let mut top = ROWS.top + (ROWS.height - total) / 2.0;
        let faded = self.faded();
        for (i, row) in shown.iter().enumerate() {
            if faded && i == shown.len() - 1 {
                let Some(mut layer) = Pixmap::new(canvas.width(), canvas.height()) else {
                    return;
                };
                rows.draw(&mut layer, row, top);
                row::fade(canvas, &layer, view, top);
                self.draw_more(canvas, view, fonts, top);
            } else {
                rows.draw(canvas, row, top);
            }
            top += ROW_HEIGHT + ROW_GAP;
        }
    }

    /// "+N" in Teko and "more", centred over the faded row.
    fn draw_more(&self, canvas: &mut Pixmap, view: &View, fonts: &FontSet, top: f32) {
        let number_size = MORE_TEXT_SIZE * MORE_NUMBER_SCALE;
        let number = Line::new(fonts, &self.more_count(), Family::Numbers, number_size);
        let more = Line::new(fonts, "more", Family::Text, MORE_TEXT_SIZE);
        let gap = MORE_GAP_EM * MORE_TEXT_SIZE;
        let mut x = ROWS.center_x() - (number.width() + gap + more.width()) / 2.0;
        let mut out = Text::new(fonts, view, &MORE_SHADOWS);
        let number_line = layout::LINE_HEIGHT * number_size;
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
                layout::NUMBER_NUDGE_EM,
            ),
            1.0,
        );
        x += number.width() + gap;
        let more_line = layout::LINE_HEIGHT * MORE_TEXT_SIZE;
        out.push(
            &more,
            x,
            baseline_px(
                fonts,
                view,
                Family::Text,
                MORE_TEXT_SIZE,
                top + (ROW_HEIGHT - more_line) / 2.0,
                more_line,
                0.0,
            ),
            1.0,
        );
        out.draw(canvas);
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

    #[test]
    fn any_other_kind_counts_maps() {
        let card = |kind: &str| -> PlaylistCard {
            serde_json::from_str(&format!(
                r#"{{"id":"x","title":"t",{kind}"total":1,"rows":[]}}"#
            ))
            .unwrap()
        };
        assert_eq!(card(r#""type":"replays","#).tab_label(), "1 replay");
        assert_eq!(card(r#""type":"maps","#).tab_label(), "1 map");
        assert_eq!(card(r#""type":"Replays","#).tab_label(), "1 map");
        assert_eq!(card("").tab_label(), "1 map");
    }
}
