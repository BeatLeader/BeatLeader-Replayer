//! The replay card: the player over their avatar, the accuracy, rank and pp, the chips and the song.

mod score;

use tiny_skia::Pixmap;

use crate::colors::Rgb;
use crate::fonts::{Family, FontSet};
use crate::images;
use crate::kit::fixed2;
use crate::layout::{self, Colors, View};
use crate::overlay;
use crate::paint::{
    self, baseline_px, Chip, ChipFill, ChipIcon, ChipRows, Picture, Tab, TabIcon, Text, CHIP,
};
use crate::preview::Images;
use crate::render::draw_body;
use crate::slots::{self, BottomLine};
use crate::text::{self, Line};

const SABER_ANGLE_DEG: f32 = -86.0;
const FULL_COMBO: &str = "FC";

#[derive(Clone, Debug, PartialEq)]
pub struct ReplayCard {
    player_name: String,
    song_name: String,
    accuracy: f64,
    rank: u32,
    pp: f64,
    /// As labelled: Expert+ for ExpertPlus.
    difficulty: String,
    /// White for one the kit doesn't know.
    difficulty_color: Rgb,
    stars: Option<f64>,
    characteristic: String,
    full_combo: bool,
    modifiers: Vec<String>,
    context: Option<&'static str>,
    cover_url: Option<String>,
    avatar_url: Option<String>,
    effect: Option<AvatarEffect>,
    left_color: Rgb,
    right_color: Rgb,
}

#[derive(Clone, Debug, PartialEq)]
struct AvatarEffect {
    url: String,
    hue_degrees: f32,
    saturation: f32,
}

impl ReplayCard {
    pub(crate) fn image_urls(&self) -> Vec<&str> {
        [
            self.cover_url.as_deref(),
            self.avatar_url.as_deref(),
            self.effect.as_ref().map(|effect| effect.url.as_str()),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    fn tab_label(&self) -> String {
        match self.stars {
            Some(stars) => format!("{} {}", self.difficulty, fixed2(stars)),
            None => self.difficulty.clone(),
        }
    }

    pub(crate) fn texts(&self) -> Vec<(String, Family)> {
        let mut texts = vec![
            (self.player_name.clone(), Family::Text),
            (self.song_name.clone(), Family::Text),
            (self.tab_label(), Family::Tab),
            (self.accuracy_text(), Family::Numbers),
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
            &self.tab_label(),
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
                difficulty: Some(self.difficulty_color),
            },
            &tab,
            overlay::logo(view),
        );

        let avatar = images
            .get(self.avatar_url.as_deref())
            .and_then(images::decode);
        Picture::new(view, layout::AVATAR, layout::AVATAR.width / 2.0).draw(
            canvas,
            avatar,
            Some(&layout::AVATAR_SHADOW),
        );
        if let (Some(effect), Some(bytes)) = (
            &self.effect,
            images.get(self.effect.as_ref().map(|effect| effect.url.as_str())),
        ) {
            paint::draw_effect(canvas, view, bytes, effect.hue_degrees, effect.saturation);
        }
        for text in [
            slots::name(&self.player_name, fonts, view, Family::Text),
            self.accuracy(fonts, view),
            self.rank(fonts, view),
        ] {
            text.draw(canvas);
        }
        let chips = self.chips(fonts);
        ChipRows::new(&chips, layout::CHIPS_WIDTH, layout::CHIPS_GAP).draw(
            canvas,
            view,
            fonts,
            layout::CHIPS_LEFT,
            layout::CHIPS_TOP,
        );
        slots::bottom_line(
            fonts,
            view,
            BottomLine {
                text: &self.song_name,
                sub: None,
                family: Family::Text,
                sizes: layout::SONG_SIZES,
                two_line_size: layout::SONG_TWO_LINE_SIZE,
                opacity: 1.0,
            },
        )
        .draw(canvas);
    }

    /// The full combo, the modifiers and the context.
    fn chips(&self, fonts: &FontSet) -> Vec<Chip> {
        let chip = |fill, icon, text: &str| Chip::new(fonts, &CHIP, fill, icon, text, false);
        let full_combo = self
            .full_combo
            .then(|| chip(ChipFill::Gold, None, FULL_COMBO));
        full_combo
            .into_iter()
            .chain(
                self.modifiers
                    .iter()
                    .map(|modifier| chip(ChipFill::Frost, None, modifier)),
            )
            .chain(
                self.context
                    .map(|context| chip(ChipFill::Dark, Some(ChipIcon::Podium), context)),
            )
            .collect()
    }

    fn accuracy_text(&self) -> String {
        format!(
            "{}% #{} \u{2022} {}pp",
            fixed2(self.accuracy * 100.0),
            self.rank,
            fixed2(self.pp)
        )
    }

    fn accuracy<'a>(&self, fonts: &'a FontSet, view: &View) -> Text<'a> {
        let area = layout::ACCURACY;
        let shaped = fonts.shape(
            &format!("{}%", fixed2(self.accuracy * 100.0)),
            Family::Numbers,
        );
        let (size, _) = text::fit_size(shaped.width, area.width, layout::ACCURACY_SIZES);
        let line = Line { shaped, size };
        let mut text = Text::new(fonts, view, &layout::TEXT_SHADOWS);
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
                layout::NUMBER_NUDGE_EM,
            ),
            1.0,
        );
        text
    }

    /// "#rank • pp" with a smaller, fainter "pp" (a flex row aligned on the baseline), or "#rank" alone without pp.
    fn rank<'a>(&self, fonts: &'a FontSet, view: &View) -> Text<'a> {
        let area = layout::RANK;
        let shape = |text: &str| fonts.shape(text, Family::Numbers);
        let rank = shape(&format!("#{}", self.rank));
        let pp = (self.pp > 0.0).then(|| (shape("\u{2022}"), shape(&fixed2(self.pp)), shape("pp")));
        // widths in ems of the row's font size
        let width = rank.width
            + pp.as_ref().map_or(0.0, |(separator, number, unit)| {
                2.0 * layout::SEPARATOR_MARGIN_EM
                    + separator.width
                    + number.width
                    + layout::UNIT_SCALE * (layout::UNIT_MARGIN_EM + unit.width)
            });
        let (size, _) = text::fit_size(width, area.width, layout::RANK_SIZES);
        let unit_size = layout::UNIT_SCALE * size;
        let baseline =
            slots::numbers_baseline(fonts, view, area, size, pp.is_some().then_some(unit_size));

        let mut text = Text::new(fonts, view, &layout::TEXT_SHADOWS);
        let mut x = area.center_x() - width * size / 2.0;
        let rank = Line { shaped: rank, size };
        text.push(&rank, x, baseline, 1.0);
        x += rank.width();
        if let Some((separator, number, unit)) = pp {
            x += layout::SEPARATOR_MARGIN_EM * size;
            let separator = Line {
                shaped: separator,
                size,
            };
            text.push(&separator, x, baseline, layout::SEPARATOR_OPACITY);
            x += separator.width() + layout::SEPARATOR_MARGIN_EM * size;
            let number = Line {
                shaped: number,
                size,
            };
            text.push(&number, x, baseline, 1.0);
            x += number.width() + layout::UNIT_MARGIN_EM * unit_size;
            let unit = Line {
                shaped: unit,
                size: unit_size,
            };
            text.push(&unit, x, baseline, layout::UNIT_OPACITY);
        }
        text
    }
}
