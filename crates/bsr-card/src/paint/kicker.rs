use tiny_skia::Pixmap;

use super::{baseline_px, Text};
use crate::fonts::{Family, FontSet};
use crate::layout::{self, View};
use crate::shapes::{self, Icon};
use crate::text::Line;

/// A small caps label with an optional icon before it.
pub(crate) struct Kicker {
    icon: Option<Icon>,
    label: Line,
    width: f32,
}

impl Kicker {
    pub(crate) fn new(fonts: &FontSet, icon: Option<Icon>, text: &str) -> Kicker {
        let label = Line {
            shaped: fonts
                .shape(&text.to_uppercase(), Family::Text)
                .spaced(layout::KICKER_TRACKING_EM),
            size: layout::KICKER_TEXT_SIZE,
        };
        let icon_width = icon.map_or(0.0, |_| layout::KICKER_ICON + layout::KICKER_GAP);
        Kicker {
            width: icon_width + label.width(),
            icon,
            label,
        }
    }

    pub(crate) fn height() -> f32 {
        (layout::KICKER_TEXT_SIZE * layout::LINE_HEIGHT).max(layout::KICKER_ICON)
    }

    /// Centred on `center_x` at `top` (CSS px).
    pub(crate) fn draw(
        &self,
        canvas: &mut Pixmap,
        view: &View,
        fonts: &FontSet,
        center_x: f32,
        top: f32,
    ) {
        let height = Kicker::height();
        let mut x = center_x - self.width / 2.0;
        let mut text = Text::new(fonts, view, &layout::SMALL_SHADOWS);
        if let Some(icon) = self.icon {
            let icon_top = top + (height - layout::KICKER_ICON) / 2.0;
            if let Some(path) = shapes::icon(
                icon,
                view.px(x),
                view.px(icon_top),
                view.px(layout::KICKER_ICON),
            ) {
                text.push_shape(path, layout::KICKER_ALPHA);
            }
            x += layout::KICKER_ICON + layout::KICKER_GAP;
        }
        let line_height = layout::KICKER_TEXT_SIZE * layout::LINE_HEIGHT;
        let baseline = baseline_px(
            fonts,
            view,
            Family::Text,
            layout::KICKER_TEXT_SIZE,
            top + (height - line_height) / 2.0,
            line_height,
            0.0,
        );
        text.push(&self.label, x, baseline, layout::KICKER_ALPHA);
        text.draw(canvas);
    }
}
