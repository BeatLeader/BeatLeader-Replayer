use tiny_skia::{Color, Pixmap};

use super::{baseline_px, css_rect, fill, rgba, white, RoundedRect, Text};
use crate::colors::Rgb;
use crate::fonts::{Family, FontSet};
use crate::images;
use crate::layout::{self, View};
use crate::raster::{self, to_byte};
use crate::shapes::{self, Icon};
use crate::text::Line;

/// The sizes of a kind of chip.
pub(crate) struct ChipStyle {
    pub(crate) height: f32,
    pub(crate) pad: f32,
    pub(crate) radius: f32,
    pub(crate) text_size: f32,
    pub(crate) gap: f32,
    pub(crate) icon: f32,
}

pub(crate) const CHIP: ChipStyle = ChipStyle {
    height: layout::CHIP_HEIGHT,
    pad: layout::CHIP_PAD,
    radius: layout::CHIP_RADIUS,
    text_size: layout::CHIP_TEXT_SIZE,
    gap: layout::CHIP_GAP,
    icon: layout::CHIP_ICON,
};

pub(crate) enum ChipFill {
    /// Frosted glass.
    Frost,
    Dark,
    /// The difficulty's colour; `off` for one present but not shown.
    Difficulty {
        color: Rgb,
        off: bool,
    },
    /// The full combo: frosted glass under gold, dark text.
    Gold,
}

pub(crate) enum ChipIcon {
    Podium,
    Shape(Icon),
}

pub(crate) struct Chip {
    style: &'static ChipStyle,
    fill: ChipFill,
    icon: Option<ChipIcon>,
    label: Line,
    star: bool,
    width: f32,
}

impl Chip {
    pub(crate) fn new(
        fonts: &FontSet,
        style: &'static ChipStyle,
        fill: ChipFill,
        icon: Option<ChipIcon>,
        text: &str,
        star: bool,
    ) -> Chip {
        let label = Line {
            shaped: fonts
                .shape(text, Family::Text)
                .spaced(layout::CHIP_TRACKING_EM),
            size: style.text_size,
        };
        let icon_width = icon
            .as_ref()
            .map_or(0.0, |icon| Chip::icon_box(style, icon).1 + style.gap);
        let star_width = if star {
            style.gap + layout::DIFFICULTY_STAR_MARGIN + layout::DIFFICULTY_STAR
        } else {
            0.0
        };
        Chip {
            width: 2.0 * style.pad + icon_width + label.width() + star_width,
            style,
            fill,
            icon,
            label,
            star,
        }
    }

    /// The icon's drawn size and the room it takes in the row: the map icon is drawn larger into negative margins.
    fn icon_box(style: &ChipStyle, icon: &ChipIcon) -> (f32, f32) {
        match icon {
            ChipIcon::Shape(Icon::Map) => {
                let size = style.icon * layout::MAP_ICON_SCALE;
                (size, size + 2.0 * layout::MAP_ICON_MARGIN)
            }
            _ => (style.icon, style.icon),
        }
    }

    fn draw(&self, canvas: &mut Pixmap, view: &View, fonts: &FontSet, left: f32, top: f32) {
        let style = self.style;
        let Some(rect) = css_rect(view, left, top, self.width, style.height) else {
            return;
        };
        let rounded = RoundedRect {
            rect,
            radius: view.px(style.radius),
        };
        let Some(shape) = rounded.path() else {
            return;
        };
        let off = matches!(self.fill, ChipFill::Difficulty { off: true, .. });
        if !off {
            rounded.shadow(canvas, view, &shape, &layout::CHIP_SHADOW, 1);
        }

        let fill_color = match self.fill {
            ChipFill::Frost => {
                frost(canvas, view, rounded);
                Color::from_rgba(1.0, 1.0, 1.0, layout::CHIP_FILL)
            }
            ChipFill::Gold => {
                frost(canvas, view, rounded);
                Some(rgba(layout::FULL_COMBO_FILL, layout::FULL_COMBO_FILL_ALPHA))
            }
            ChipFill::Dark => Color::from_rgba(0.0, 0.0, 0.0, layout::CONTEXT_FILL),
            ChipFill::Difficulty { color, off: false } => {
                Some(rgba(color, layout::DIFFICULTY_FILL))
            }
            ChipFill::Difficulty { color, off: true } => {
                // the colour at 26 % over black at 0.2, premultiplied
                let alpha = layout::DIFFICULTY_OFF_MIX
                    + (1.0 - layout::DIFFICULTY_OFF_MIX) * layout::DIFFICULTY_OFF_BACK;
                let share = layout::DIFFICULTY_OFF_MIX / alpha;
                let [red, green, blue] = color.to_unit().map(|channel| channel * share);
                Color::from_rgba(red, green, blue, alpha)
            }
        };
        if let Some(color) = fill_color {
            fill(canvas, &shape, color);
        }
        let ink = if off {
            layout::DIFFICULTY_OFF_TEXT_OPACITY
        } else {
            1.0
        };
        let mut x = left + style.pad;
        if let Some(icon) = &self.icon {
            let (size, room) = Chip::icon_box(style, icon);
            let icon_left = x + (room - size) / 2.0;
            let icon_top = top + (style.height - size) / 2.0;
            let path = match icon {
                ChipIcon::Podium => {
                    shapes::podium(view.px(icon_left), view.px(icon_top), view.px(size))
                }
                ChipIcon::Shape(icon) => {
                    shapes::icon(*icon, view.px(icon_left), view.px(icon_top), view.px(size))
                }
            };
            if let Some(path) = path {
                fill(canvas, &path, white(ink));
            }
            x += room + style.gap;
        }
        let baseline = baseline_px(
            fonts,
            view,
            Family::Text,
            style.text_size,
            top + (style.height - style.text_size) / 2.0,
            style.text_size,
            0.0,
        );
        let mut text = Text::new(fonts, view, &[]);
        if matches!(self.fill, ChipFill::Gold) {
            text = text.colored(layout::FULL_COMBO_TEXT_COLOR);
        }
        text.push(&self.label, x, baseline, ink);
        text.draw(canvas);
        if self.star {
            let x = x + self.label.width() + style.gap + layout::DIFFICULTY_STAR_MARGIN;
            let star_top = top + (style.height - layout::DIFFICULTY_STAR) / 2.0;
            if let Some(path) = shapes::star(
                view.px(x),
                view.px(star_top),
                view.px(layout::DIFFICULTY_STAR),
            ) {
                fill(canvas, &path, white(ink));
            }
        }
    }
}

/// Chips in centred rows of at most `width` CSS px, `gap` apart.
pub(crate) struct ChipRows<'c> {
    rows: Vec<Vec<&'c Chip>>,
    width: f32,
    gap: f32,
}

impl<'c> ChipRows<'c> {
    pub(crate) fn new(chips: &'c [Chip], width: f32, gap: f32) -> ChipRows<'c> {
        let mut rows: Vec<Vec<&Chip>> = Vec::new();
        let mut row_width = 0.0;
        for chip in chips {
            match rows.last_mut() {
                Some(row) if row_width + gap + chip.width <= width => {
                    row_width += gap + chip.width;
                    row.push(chip);
                }
                _ => {
                    row_width = chip.width;
                    rows.push(vec![chip]);
                }
            }
        }
        ChipRows { rows, width, gap }
    }

    fn row_height(row: &[&Chip]) -> f32 {
        row.iter().map(|chip| chip.style.height).fold(0.0, f32::max)
    }

    pub(crate) fn height(&self) -> f32 {
        self.rows
            .iter()
            .map(|row| ChipRows::row_height(row))
            .sum::<f32>()
            + self.gap * self.rows.len().saturating_sub(1) as f32
    }

    /// Each row centred in the `width` from `left`, the first at `top` (CSS px).
    pub(crate) fn draw(
        &self,
        canvas: &mut Pixmap,
        view: &View,
        fonts: &FontSet,
        left: f32,
        top: f32,
    ) {
        let gap = self.gap;
        let mut y = top;
        for (index, row) in self.rows.iter().enumerate() {
            if index > 0 {
                y += gap;
            }
            let row_width =
                row.iter().map(|chip| chip.width).sum::<f32>() + gap * (row.len() - 1) as f32;
            let mut x = left + (self.width - row_width) / 2.0;
            let height = ChipRows::row_height(row);
            for chip in row {
                chip.draw(
                    canvas,
                    view,
                    fonts,
                    x,
                    y + (height - chip.style.height) / 2.0,
                );
                x += chip.width + gap;
            }
            y += height;
        }
    }
}

/// What is under the chip, blurred within its box and saturated.
fn frost(canvas: &mut Pixmap, view: &View, rounded: RoundedRect) {
    let rect = rounded.rect;
    let (canvas_width, canvas_height) = (canvas.width() as usize, canvas.height() as usize);
    let x0 = rect.left().floor().max(0.0) as usize;
    let y0 = rect.top().floor().max(0.0) as usize;
    let x1 = (rect.right().ceil() as usize).min(canvas_width);
    let y1 = (rect.bottom().ceil() as usize).min(canvas_height);
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let width = x1 - x0;
    let pixels = canvas.data_mut();
    let mut backdrop: Vec<u8> = (y0..y1)
        .flat_map(|y| {
            pixels[(y * canvas_width + x0) * 4..(y * canvas_width + x1) * 4]
                .as_chunks::<4>()
                .0
                .iter()
                .flat_map(|pixel| [pixel[0], pixel[1], pixel[2]])
                .collect::<Vec<u8>>()
        })
        .collect();
    raster::blur(&mut backdrop, width, 3, view.px(layout::CHIP_BACKDROP_BLUR));
    let saturate = images::saturate(layout::CHIP_BACKDROP_SATURATE);
    for y in y0..y1 {
        for x in x0..x1 {
            let coverage = rounded.coverage(x, y);
            if coverage == 0.0 {
                continue;
            }
            let source = &backdrop[((y - y0) * width + x - x0) * 3..][..3];
            let filtered = images::apply(
                &saturate,
                [source[0], source[1], source[2]].map(|value| f32::from(value) / 255.0),
            );
            let pixel = &mut pixels[(y * canvas_width + x) * 4..][..3];
            for (channel, value) in pixel.iter_mut().zip(filtered) {
                let current = f32::from(*channel);
                *channel = to_byte(current + (value * 255.0 - current) * coverage);
            }
        }
    }
}
