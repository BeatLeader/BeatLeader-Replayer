use tiny_skia::{FillRule, Mask, PathBuilder, Pixmap, Transform};

use super::baseline_px;
use crate::fonts::{Family, FontSet};
use crate::layout::{self, View};
use crate::raster::{self, to_byte, Region};
use crate::shapes::{self, Icon};
use crate::text::Line;

include!(concat!(env!("OUT_DIR"), "/characteristics.rs"));

/// What the tab shows before its label.
pub(crate) enum TabIcon {
    /// A characteristic's icon (web/assets/characteristics), by its file stem.
    Characteristic(&'static str),
    Shape(Icon),
    None,
}

/// The tab in the frame's top right corner: an icon, the label and an optional star in translucent white.
pub(crate) struct Tab {
    icon: TabIcon,
    label: Line,
    star: bool,
    width: f32,
    pub(crate) height: f32,
}

impl Tab {
    pub(crate) fn new(fonts: &FontSet, icon: TabIcon, text: &str, star: bool) -> Tab {
        let label = Line::new(fonts, text, Family::Tab, layout::TAB_TEXT_SIZE);
        let icon_width = match icon {
            TabIcon::None => 0.0,
            _ => layout::TAB_ICON + layout::TAB_GAP,
        };
        let star_width = if star {
            layout::TAB_GAP
                + layout::TAB_STAR_MARGIN_EM * layout::TAB_TEXT_SIZE
                + layout::TAB_ICON * layout::TAB_STAR
        } else {
            0.0
        };
        Tab {
            width: 2.0 * (layout::TAB_PAD + 2.0) + icon_width + label.width() + star_width,
            height: (layout::FRAME + layout::TAB_BELOW_FRAME)
                .max(layout::TAB_ICON + 2.0 * layout::TAB_PAD),
            icon,
            label,
            star,
        }
    }

    /// The tab's width with its left edge on a whole px.
    pub(crate) fn notch_width(&self) -> f32 {
        layout::WIDTH - (layout::WIDTH - self.width).round()
    }

    pub(crate) fn draw(&self, canvas: &mut Pixmap, view: &View, fonts: &FontSet) {
        let left = layout::WIDTH - self.width;
        let area_left = view.px(left).floor().max(0.0) as usize;
        let (area_width, area_height) = (
            view.width as usize - area_left,
            view.px(self.height).ceil() as usize,
        );
        let (Some(mut coverage), Some(mut label)) = (
            Mask::new(area_width as u32, area_height as u32),
            Mask::new(area_width as u32, area_height as u32),
        ) else {
            return;
        };
        let to_area = Transform::from_translate(-(area_left as f32), 0.0);

        let mut x = left + layout::TAB_PAD + 2.0;
        let icon_top = (self.height - layout::TAB_ICON) / 2.0;
        match self.icon {
            TabIcon::Characteristic(stem) => {
                add_icon(&mut coverage, view, stem, (x, icon_top), area_left);
            }
            TabIcon::Shape(icon) => {
                if let Some(path) = shapes::icon(
                    icon,
                    view.px(x),
                    view.px(icon_top),
                    view.px(layout::TAB_ICON),
                ) {
                    coverage.fill_path(&path, FillRule::Winding, true, to_area);
                }
            }
            TabIcon::None => {}
        }
        if !matches!(self.icon, TabIcon::None) {
            x += layout::TAB_ICON + layout::TAB_GAP;
        }
        let mut glyphs = PathBuilder::new();
        let baseline = baseline_px(
            fonts,
            view,
            Family::Tab,
            layout::TAB_TEXT_SIZE,
            (self.height - layout::TAB_TEXT_SIZE) / 2.0,
            layout::TAB_TEXT_SIZE,
            0.0,
        );
        self.label.shaped.append_to(
            fonts,
            &mut glyphs,
            view.px(x),
            baseline,
            view.px(layout::TAB_TEXT_SIZE),
        );
        if let Some(path) = glyphs.finish() {
            label.fill_path(&path, FillRule::Winding, true, to_area);
        }
        if self.star {
            x += self.label.width()
                + layout::TAB_GAP
                + layout::TAB_STAR_MARGIN_EM * layout::TAB_TEXT_SIZE;
            let size = layout::TAB_ICON * layout::TAB_STAR;
            if let Some(path) = shapes::star(
                view.px(x),
                view.px((self.height - size) / 2.0),
                view.px(size),
            ) {
                coverage.fill_path(&path, FillRule::Winding, true, to_area);
            }
        }

        let gamma = raster::glyph_gamma([1.0; 3]);
        let width = view.width as usize;
        let pixels = canvas.data_mut();
        for y in 0..area_height.min(view.height as usize) {
            for x in 0..area_width {
                let i = y * area_width + x;
                let (shape, glyph) = (coverage.data()[i], label.data()[i]);
                if shape == 0 && glyph == 0 {
                    continue;
                }
                let alpha = (f32::from(shape) + f32::from(gamma[usize::from(glyph)])).min(255.0)
                    / 255.0
                    * layout::TAB_ALPHA;
                for channel in &mut pixels[(y * width + area_left + x) * 4..][..3] {
                    let current = f32::from(*channel);
                    *channel = to_byte(current + alpha * (255.0 - current));
                }
            }
        }
    }
}

/// A characteristic's icon (`top_left` and size TAB_ICON in CSS px) added to a coverage mask starting at device
/// column `area_left`.
fn add_icon(coverage: &mut Mask, view: &View, stem: &str, top_left: (f32, f32), area_left: usize) {
    let Some((_, alpha)) = ICONS.iter().find(|(name, _)| *name == stem) else {
        return;
    };
    let (left, top, size) = (
        view.px(top_left.0),
        view.px(top_left.1),
        view.px(layout::TAB_ICON),
    );
    let (first_x, first_y) = (left.floor(), top.floor());
    let (columns, rows) = (
        ((left + size).ceil() - first_x) as usize,
        ((top + size).ceil() - first_y) as usize,
    );
    let per_px = ICON_PX as f32 / size;
    let region = Region {
        x: (first_x - left) * per_px,
        y: (first_y - top) * per_px,
        width: columns as f32 * per_px,
        height: rows as f32 * per_px,
    };
    let icon = raster::resample(alpha, ICON_PX as usize, 1, region, columns, rows);
    let (mask_width, mask_height) = (coverage.width() as usize, coverage.height() as usize);
    let data = coverage.data_mut();
    for (row, y) in icon.chunks_exact(columns).zip(first_y as usize..) {
        if y >= mask_height {
            break;
        }
        for (&value, x) in row.iter().zip(first_x as usize..) {
            if let Some(x) = x.checked_sub(area_left).filter(|&x| x < mask_width) {
                let target = &mut data[y * mask_width + x];
                *target = target.saturating_add(value);
            }
        }
    }
}
