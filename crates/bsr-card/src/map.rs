//! The map card (beatleader-server docs/map-preview-v2.html), for player links that open a map without a replay: the
//! song's artist top left over the map's cover, the mapper, numbers and difficulties on the right, the song along the
//! bottom, "Map preview" in the tab.

use serde::Deserialize;
use tiny_skia::Pixmap;

use crate::fonts::{Family, FontSet};
use crate::images;
use crate::kit;
use crate::layout::{self as l, Area, Colors, Shadow, View};
use crate::overlay;
use crate::paint::{
    self, baseline_px, fixed2, Chip, ChipFill, Kicker, Picture, Tab, TabIcon, Text, CHIP,
};
use crate::render::{draw_body, Images};
use crate::replay::{self, numbers_baseline, BottomLine};
use crate::score::{DEFAULT_LEFT_COLOR, DEFAULT_RIGHT_COLOR};
use crate::shapes::Icon;
use crate::text::{self, Line};

/// The map's fields as the card shows them (the page's CARDS entries).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MapCard {
    /// The map's cover: the background and the picture.
    #[serde(default)]
    pub cover: Option<String>,
    pub song_name: String,
    #[serde(default)]
    pub sub_name: String,
    /// The song's artist.
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub mapper: String,
    pub bpm: f64,
    /// Seconds.
    pub duration: f64,
    pub njs: f64,
    /// The shown difficulty's game name (ExpertPlus).
    pub difficulty: String,
    /// The shown mode's difficulties, in any order.
    #[serde(default)]
    pub difficulties: Vec<String>,
    /// The shown difficulty's stars when it is ranked.
    #[serde(default)]
    pub stars: Option<f64>,
    /// How many other modes the map has.
    #[serde(default)]
    pub other_modes: u32,
}

const TAB_TEXT: &str = "Map preview";
const KICKER: &str = "Mapped by";

/// `.art`: the cover where the replay card has the avatar.
const ART: Area = Area {
    left: 143.0 - 70.0,
    top: 134.0 - 70.0,
    width: 140.0,
    height: 140.0,
};
const ART_RADIUS: f32 = 16.0;
const ART_SHADOW: Shadow = Shadow {
    y: 8.0,
    blur: 22.0,
    alpha: 0.5,
};

/// `.info`: a centred column.
const INFO: Area = Area {
    left: 251.0,
    top: 40.0,
    width: 236.0,
    height: 160.0,
};
const INFO_GAP: f32 = 7.0;
const MAPPER_SIZES: (f32, f32) = (20.0, 12.0);
const MAPPER_OPACITY: f32 = 0.86;
const STATS_SIZES: (f32, f32) = (42.0, 26.0);
const UNIT_SCALE: f32 = 0.56;
const UNIT_OPACITY: f32 = 0.82;
const UNIT_MARGIN_EM: f32 = 0.08;
const SEP_OPACITY: f32 = 0.5;
const SEP_MARGIN_EM: f32 = 0.26;
const CHIPS_MARGIN: f32 = 3.0;

impl MapCard {
    pub fn image_urls(&self) -> Vec<&str> {
        self.cover.as_deref().into_iter().collect()
    }

    fn chips(&self, fonts: &FontSet) -> Vec<Chip> {
        let mut chips: Vec<Chip> = kit::ORDER
            .iter()
            .filter(|name| {
                **name == self.difficulty || self.difficulties.iter().any(|d| d == *name)
            })
            .map(|name| {
                let difficulty = kit::difficulty(name);
                let shown = *name == self.difficulty;
                let stars = self.stars.filter(|stars| shown && *stars > 0.0);
                let label = match stars {
                    Some(stars) => format!("{} {}", difficulty.short, fixed2(stars)),
                    None => difficulty.short,
                };
                Chip::new(
                    fonts,
                    &CHIP,
                    ChipFill::Difficulty {
                        color: difficulty.color,
                        off: !shown,
                    },
                    None,
                    &label,
                    stars.is_some(),
                )
            })
            .collect();
        if let Some(text) = self.modes_text() {
            chips.push(Chip::new(fonts, &CHIP, ChipFill::Dark, None, &text, false));
        }
        chips
    }

    fn modes_text(&self) -> Option<String> {
        match self.other_modes {
            0 => None,
            1 => Some("+1 mode".to_owned()),
            n => Some(format!("+{n} modes")),
        }
    }

    fn stats(&self) -> [String; 3] {
        [
            kit::js_number(self.bpm),
            kit::duration(self.duration),
            kit::js_number(kit::js_round(self.njs * 10.0) / 10.0),
        ]
    }

    pub fn texts(&self) -> Vec<(String, Family)> {
        let mut texts = vec![
            (TAB_TEXT.to_owned(), Family::Tab),
            (self.author.clone(), Family::Text),
            (KICKER.to_uppercase(), Family::Text),
            (self.mapper.clone(), Family::Bold),
            (self.stats().join("\u{2022}") + "bpmnjs", Family::Numbers),
            (self.song_name.clone(), Family::Text),
            (self.sub_name.clone(), Family::Text),
        ];
        for name in kit::ORDER {
            texts.push((kit::difficulty(name).short + " 0123456789.", Family::Text));
        }
        texts.extend(self.modes_text().map(|text| (text, Family::Text)));
        texts
    }

    pub(crate) fn draw(&self, canvas: &mut Pixmap, view: &View, fonts: &FontSet, images: &Images) {
        let tab = Tab::new(fonts, TabIcon::Shape(Icon::Play), TAB_TEXT, false);
        let cover = images.get(self.cover.as_deref());
        draw_body(
            canvas,
            view,
            fonts,
            cover,
            &Colors::kit((DEFAULT_LEFT_COLOR, DEFAULT_RIGHT_COLOR)),
            &tab,
            overlay::logo(view),
        );
        Picture::new(view, ART, ART_RADIUS).draw(
            canvas,
            cover.and_then(images::decode),
            Some(&ART_SHADOW),
        );
        replay::name(&self.author, fonts, view, Family::Text).draw(canvas);
        self.draw_info(canvas, view, fonts);
        replay::bottom_line(
            fonts,
            view,
            BottomLine {
                text: &self.song_name,
                sub: Some(&self.sub_name),
                family: Family::Text,
                sizes: l::SONG_SIZES,
                two_lines: l::SONG_TWO_LINES,
                opacity: 1.0,
            },
        )
        .draw(canvas);
    }

    /// The kicker, the mapper, the numbers and the chips, as a column centred in INFO.
    fn draw_info(&self, canvas: &mut Pixmap, view: &View, fonts: &FontSet) {
        let kicker = Kicker::new(fonts, None, KICKER);
        let mapper_shaped = fonts.shape(&self.mapper, Family::Bold);
        let (mapper_size, _) = text::fit_size(mapper_shaped.width, INFO.width, MAPPER_SIZES);
        let mapper = Line {
            shaped: mapper_shaped,
            size: mapper_size,
        };
        let stats = Stats::new(fonts, &self.stats());
        let chips = self.chips(fonts);
        let chips_height = paint::chip_rows_height(&chips, INFO.width, l::CHIPS_GAP);

        let heights = [
            Kicker::height(),
            mapper.size,
            stats.size,
            CHIPS_MARGIN + chips_height,
        ];
        let total = heights.iter().sum::<f32>() + INFO_GAP * (heights.len() - 1) as f32;
        let mut top = INFO.top + (INFO.height - total) / 2.0;
        let center = INFO.center_x();

        kicker.draw(canvas, view, fonts, center, top);
        top += heights[0] + INFO_GAP;

        let mut text = Text::new(fonts, view, &l::TEXT_SHADOWS);
        text.push(
            &mapper,
            center - mapper.width() / 2.0,
            baseline_px(
                fonts,
                view,
                Family::Bold,
                mapper.size,
                top,
                mapper.size,
                0.0,
            ),
            MAPPER_OPACITY,
        );
        text.draw(canvas);
        top += heights[1] + INFO_GAP;

        stats.draw(canvas, view, fonts, center, top);
        top += heights[2] + INFO_GAP;

        paint::draw_chip_rows(
            canvas,
            view,
            fonts,
            &chips,
            (INFO.left, top + CHIPS_MARGIN, INFO.width),
            l::CHIPS_GAP,
        );
    }
}

/// `.line.stats`: "228bpm • 2:38 • 19njs" in Teko, the units smaller and fainter, as large as fits.
struct Stats {
    numbers: Vec<Line>,
    units: [Line; 2],
    sep: Line,
    size: f32,
    width: f32,
}

impl Stats {
    fn new(fonts: &FontSet, values: &[String; 3]) -> Stats {
        let shape = |text: &str| fonts.shape(text, Family::Numbers);
        let numbers: Vec<_> = values.iter().map(|value| shape(value)).collect();
        let units = [shape("bpm"), shape("njs")];
        let sep = shape("\u{2022}");
        // in ems of the line's size
        let width = numbers.iter().map(|number| number.width).sum::<f32>()
            + units
                .iter()
                .map(|unit| UNIT_SCALE * (UNIT_MARGIN_EM + unit.width))
                .sum::<f32>()
            + 2.0 * (sep.width + 2.0 * SEP_MARGIN_EM);
        let (size, _) = text::fit_size(width, INFO.width, STATS_SIZES);
        let unit_size = UNIT_SCALE * size;
        let [bpm, njs] = units;
        Stats {
            numbers: numbers
                .into_iter()
                .map(|shaped| Line { shaped, size })
                .collect(),
            units: [
                Line {
                    shaped: bpm,
                    size: unit_size,
                },
                Line {
                    shaped: njs,
                    size: unit_size,
                },
            ],
            sep: Line { shaped: sep, size },
            size,
            width: width * size,
        }
    }

    fn draw(&self, canvas: &mut Pixmap, view: &View, fonts: &FontSet, center: f32, top: f32) {
        let area = Area {
            left: INFO.left,
            top,
            width: INFO.width,
            height: self.size,
        };
        let unit_size = UNIT_SCALE * self.size;
        let baseline = numbers_baseline(fonts, view, area, self.size, Some(unit_size));
        let mut text = Text::new(fonts, view, &l::TEXT_SHADOWS);
        let mut x = center - self.width / 2.0;
        for (i, number) in self.numbers.iter().enumerate() {
            if i > 0 {
                x += SEP_MARGIN_EM * self.size;
                text.push(&self.sep, x, baseline, SEP_OPACITY);
                x += self.sep.width() + SEP_MARGIN_EM * self.size;
            }
            text.push(number, x, baseline, 1.0);
            x += number.width();
            let unit = match i {
                0 => Some(&self.units[0]),
                2 => Some(&self.units[1]),
                _ => None,
            };
            if let Some(unit) = unit {
                x += UNIT_MARGIN_EM * unit_size;
                text.push(unit, x, baseline, UNIT_OPACITY);
                x += unit.width();
            }
        }
        text.draw(canvas);
    }
}
