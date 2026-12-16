//! What the cards share, at the card's device scale.

mod chip;
mod kicker;
mod picture;
mod rounded;
mod tab;
mod text;

use tiny_skia::{Color, FillRule, Mask, Paint, Path, Pixmap, Rect, Transform};

use crate::colors::Rgb;
use crate::fonts::{Family, FontSet};
use crate::layout::{Shadow, View};
use crate::raster::Soft;

pub(crate) use chip::{Chip, ChipFill, ChipIcon, ChipRows, ChipStyle, CHIP};
pub(crate) use kicker::Kicker;
pub(crate) use picture::{draw_effect, Picture};
pub(crate) use rounded::RoundedRect;
pub(crate) use tab::{Tab, TabIcon};
pub(crate) use text::Text;

/// The coverage of a path in CSS px.
pub(crate) fn fill_mask(view: &View, path: &Path) -> Option<Mask> {
    let mut mask = Mask::new(view.width, view.height)?;
    mask.fill_path(
        path,
        FillRule::Winding,
        true,
        Transform::from_scale(view.scale, view.scale),
    );
    Some(mask)
}

pub(crate) fn fill(canvas: &mut Pixmap, path: &Path, color: Color) {
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(color);
    canvas.fill_path(path, &paint, FillRule::Winding, Transform::identity(), None);
}

pub(crate) fn rgba(color: Rgb, alpha: f32) -> Color {
    let mut rgba = Color::from_rgba8(color.0, color.1, color.2, 255);
    rgba.set_alpha(alpha.clamp(0.0, 1.0));
    rgba
}

pub(crate) fn white(alpha: f32) -> Color {
    Color::from_rgba(1.0, 1.0, 1.0, alpha).unwrap_or(Color::WHITE)
}

/// The coverage of the device pixel (x, y) by a circle.
pub(crate) fn circle_coverage(center: (f32, f32), radius: f32, x: usize, y: usize) -> f32 {
    let (dx, dy) = (x as f32 + 0.5 - center.0, y as f32 + 0.5 - center.1);
    (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0)
}

/// The baseline in device px of text at `size` in a line box `line_height` tall at `top` (CSS px), moved down by
/// `nudge_em`: the fonts' ascent and descent rounded at the device scale, the glyphs on whole device pixel rows.
pub(crate) fn baseline_px(
    fonts: &FontSet,
    view: &View,
    family: Family,
    size: f32,
    top: f32,
    line_height: f32,
    nudge_em: f32,
) -> f32 {
    (view.px(top)
        + fonts.baseline(family, view.px(size), view.px(line_height))
        + nudge_em * view.px(size))
    .round()
}

pub(crate) fn css_rect(view: &View, left: f32, top: f32, width: f32, height: f32) -> Option<Rect> {
    Rect::from_xywh(view.px(left), view.px(top), view.px(width), view.px(height))
}

/// The smallest rectangle around the paths' bounds.
pub(crate) fn bounds_of<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Option<Rect> {
    paths.into_iter().map(Path::bounds).reduce(|a, b| {
        Rect::from_ltrb(
            a.left().min(b.left()),
            a.top().min(b.top()),
            a.right().max(b.right()),
            a.bottom().max(b.bottom()),
        )
        .unwrap_or(a)
    })
}

/// The shadow of `shape` (device px, within `bounds`) made at 1/`divisor` of the card's resolution: only where
/// `inside(x, y)`, the shape's coverage of the device pixel, leaves room.
pub(crate) fn box_shadow(
    canvas: &mut Pixmap,
    view: &View,
    shadow: &Shadow,
    (shape, bounds): (&Path, Rect),
    divisor: usize,
    inside: impl Fn(usize, usize) -> f32,
) {
    let sigma = view.px(shadow.blur / 2.0);
    let mut soft = Soft::new(bounds, sigma, divisor);
    soft.add(shape, 1.0);
    soft.blur(sigma);
    let width = canvas.width() as usize;
    soft.shade(
        canvas.data_mut(),
        width,
        view.px(shadow.y),
        shadow.alpha,
        |x, y| 1.0 - inside(x, y),
    );
}
