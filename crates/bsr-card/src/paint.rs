//! What the cards share (beatleader-server docs/preview-v2-kit.css): text under its shadows, the tab, chips, pictures,
//! the small caps kicker, drawn as Chrome draws the page at the card's device scale.

use image::RgbaImage;
use tiny_skia::{Color, FillRule, Mask, Paint, Path, PathBuilder, Pixmap, Rect, Transform};

use crate::fonts::{Family, FontSet};
use crate::images;
use crate::layout::{self as l, Area, Shadow, View};
use crate::raster::{self, to_byte, Blend, Coverage, Layer, Region, Soft};
use crate::score::Rgb;
use crate::shapes::{self, Icon};
use crate::text::Line;

include!(concat!(env!("OUT_DIR"), "/characteristics.rs"));

/// The coverage of a path in CSS px.
pub fn fill_mask(view: &View, path: &Path) -> Option<Mask> {
    let mut mask = Mask::new(view.width, view.height)?;
    mask.fill_path(
        path,
        FillRule::Winding,
        true,
        Transform::from_scale(view.scale, view.scale),
    );
    Some(mask)
}

pub fn fill(canvas: &mut Pixmap, path: &Path, color: Color) {
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(color);
    canvas.fill_path(path, &paint, FillRule::Winding, Transform::identity(), None);
}

pub fn rgba(color: Rgb, alpha: f32) -> Color {
    Color::from_rgba8(color.0, color.1, color.2, 255).with_alpha(alpha)
}

trait WithAlpha {
    fn with_alpha(self, alpha: f32) -> Color;
}

impl WithAlpha for Color {
    fn with_alpha(mut self, alpha: f32) -> Color {
        self.set_alpha(alpha.clamp(0.0, 1.0));
        self
    }
}

/// Glyphs in `color` at `opacity` over the premultiplied canvas, through Chrome's glyph `gamma`.
pub fn fill_glyphs(
    canvas: &mut Pixmap,
    path: &Path,
    color: [f32; 3],
    opacity: f32,
    gamma: &[u8; 256],
) {
    let Some(coverage) = Coverage::new(path, canvas.width(), canvas.height()) else {
        return;
    };
    let width = canvas.width() as usize;
    let mask_width = coverage.mask.width() as usize;
    let pixels = canvas.data_mut();
    for (row, values) in coverage.mask.data().chunks_exact(mask_width).enumerate() {
        let start = ((coverage.top + row) * width + coverage.left) * 4;
        for (pixel, &value) in pixels[start..][..mask_width * 4]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(values)
        {
            if value == 0 {
                continue;
            }
            let alpha = f32::from(gamma[usize::from(value)]) / 255.0 * opacity;
            for (channel, target) in pixel.iter_mut().zip([color[0], color[1], color[2], 1.0]) {
                let c = f32::from(*channel);
                *channel = to_byte(c + alpha * (target * 255.0 - c));
            }
        }
    }
}

/// The page's fixed2(): rounded half up to hundredths.
pub fn fixed2(value: f64) -> String {
    format!("{:.2}", (value * 100.0).round() / 100.0)
}

/// The coverage of the device pixel (x, y) by a circle.
pub fn circle_coverage(center: (f32, f32), radius: f32, x: usize, y: usize) -> f32 {
    let (dx, dy) = (x as f32 + 0.5 - center.0, y as f32 + 0.5 - center.1);
    (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0)
}

/// The coverage of the device pixel (x, y) by a rounded rectangle.
pub fn rounded_rect_coverage(rect: Rect, radius: f32, x: usize, y: usize) -> f32 {
    let (half_width, half_height) = (rect.width() / 2.0, rect.height() / 2.0);
    let qx = (x as f32 + 0.5 - rect.left() - half_width).abs() - half_width + radius;
    let qy = (y as f32 + 0.5 - rect.top() - half_height).abs() - half_height + radius;
    let (ox, oy) = (qx.max(0.0), qy.max(0.0));
    let distance = (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - radius;
    (0.5 - distance).clamp(0.0, 1.0)
}

/// The baseline in device px of text at `size` in a line box `line_height` tall at `top` (CSS px), moved down by
/// `nudge_em`: Chrome lays the card out at its device scale (fonts at their device px sizes, their ascent and descent
/// rounded there) and draws glyphs on whole device pixel rows.
pub fn baseline_px(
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

pub fn css_rect(view: &View, left: f32, top: f32, width: f32, height: f32) -> Option<Rect> {
    Rect::from_xywh(view.px(left), view.px(top), view.px(width), view.px(height))
}

/// A text element: its runs' outlines in device px with their opacities, under the element's text shadows.
pub struct Text<'a> {
    fonts: &'a FontSet,
    view: View,
    shadows: &'static [Shadow],
    color: [f32; 3],
    pub inks: Vec<Ink>,
}

pub struct Ink {
    pub path: Path,
    pub opacity: f32,
    /// Glyphs get Chrome's glyph gamma, icons don't.
    pub glyphs: bool,
}

impl<'a> Text<'a> {
    pub fn new(fonts: &'a FontSet, view: &View, shadows: &'static [Shadow]) -> Text<'a> {
        Text {
            fonts,
            view: *view,
            shadows,
            color: [1.0; 3],
            inks: Vec::new(),
        }
    }

    pub fn colored(mut self, color: Rgb) -> Text<'a> {
        self.color = [color.0, color.1, color.2].map(|c| f32::from(c) / 255.0);
        self
    }

    /// `line` with its pen at `x` CSS px on the `baseline` (device px).
    pub fn push(&mut self, line: &Line, x: f32, baseline: f32, opacity: f32) {
        if line.shaped.is_empty() {
            return;
        }
        let mut path = PathBuilder::new();
        line.shaped.append_to(
            self.fonts,
            &mut path,
            self.view.px(x),
            baseline,
            self.view.px(line.size),
        );
        if let Some(path) = path.finish() {
            self.inks.push(Ink {
                path,
                opacity,
                glyphs: true,
            });
        }
    }

    /// An icon in the text's colour (device px).
    pub fn push_shape(&mut self, path: Path, opacity: f32) {
        self.inks.push(Ink {
            path,
            opacity,
            glyphs: false,
        });
    }

    pub fn draw(&self, canvas: &mut Pixmap) {
        let Some(bounds) = self
            .inks
            .iter()
            .map(|ink| ink.path.bounds())
            .reduce(|a, b| {
                Rect::from_ltrb(
                    a.left().min(b.left()),
                    a.top().min(b.top()),
                    a.right().max(b.right()),
                    a.bottom().max(b.bottom()),
                )
                .unwrap_or(a)
            })
        else {
            return;
        };
        let width = canvas.width() as usize;
        for shadow in self.shadows.iter().rev() {
            let sigma = self.view.px(shadow.blur / 2.0);
            let mut soft = Soft::new(bounds, sigma, if shadow.blur >= 8.0 { 4 } else { 1 });
            for ink in &self.inks {
                soft.add(&ink.path, ink.opacity);
            }
            soft.blur(sigma);
            soft.shade(
                canvas.data_mut(),
                width,
                self.view.px(shadow.y),
                shadow.alpha,
                |_, _| 1.0,
            );
        }
        let gamma = raster::glyph_gamma(self.color);
        let linear: [u8; 256] = std::array::from_fn(|i| i as u8);
        for ink in &self.inks {
            let table = if ink.glyphs { &gamma } else { &linear };
            fill_glyphs(canvas, &ink.path, self.color, ink.opacity, table);
        }
    }
}

/// What the tab shows before its label.
pub enum TabIcon {
    /// A characteristic's icon (web/assets/characteristics), by its file stem.
    Characteristic(&'static str),
    Shape(Icon),
    None,
}

/// The tab in the frame's top right corner: an icon, the label and an optional star in translucent white.
pub struct Tab {
    icon: TabIcon,
    label: Line,
    star: bool,
    width: f32,
    pub height: f32,
}

impl Tab {
    pub fn new(fonts: &FontSet, icon: TabIcon, text: &str, star: bool) -> Tab {
        let label = Line::new(fonts, text, Family::Tab, l::TAB_TEXT);
        let icon_width = match icon {
            TabIcon::None => 0.0,
            _ => l::TAB_ICON + l::TAB_GAP,
        };
        let star_width = if star {
            l::TAB_GAP + l::TAB_STAR_MARGIN_EM * l::TAB_TEXT + l::TAB_ICON * l::TAB_STAR
        } else {
            0.0
        };
        Tab {
            width: 2.0 * (l::TAB_PAD + 2.0) + icon_width + label.width() + star_width,
            height: (l::FRAME + l::TAB_BELOW_FRAME).max(l::TAB_ICON + 2.0 * l::TAB_PAD),
            icon,
            label,
            star,
        }
    }

    /// The tab's offsetWidth: Blink snaps a box at a fractional left edge to whole px.
    pub fn notch_width(&self) -> f32 {
        l::WIDTH - (l::WIDTH - self.width).round()
    }

    pub fn draw(&self, canvas: &mut Pixmap, view: &View, fonts: &FontSet) {
        let left = l::WIDTH - self.width;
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

        let mut x = left + l::TAB_PAD + 2.0;
        let icon_top = (self.height - l::TAB_ICON) / 2.0;
        match self.icon {
            TabIcon::Characteristic(stem) => {
                add_icon(&mut coverage, view, stem, (x, icon_top), area_left);
            }
            TabIcon::Shape(icon) => {
                if let Some(path) =
                    shapes::icon(icon, view.px(x), view.px(icon_top), view.px(l::TAB_ICON))
                {
                    coverage.fill_path(&path, FillRule::Winding, true, to_area);
                }
            }
            TabIcon::None => {}
        }
        if !matches!(self.icon, TabIcon::None) {
            x += l::TAB_ICON + l::TAB_GAP;
        }
        let mut glyphs = PathBuilder::new();
        let baseline = baseline_px(
            fonts,
            view,
            Family::Tab,
            l::TAB_TEXT,
            (self.height - l::TAB_TEXT) / 2.0,
            l::TAB_TEXT,
            0.0,
        );
        self.label.shaped.append_to(
            fonts,
            &mut glyphs,
            view.px(x),
            baseline,
            view.px(l::TAB_TEXT),
        );
        if let Some(path) = glyphs.finish() {
            label.fill_path(&path, FillRule::Winding, true, to_area);
        }
        if self.star {
            x += self.label.width() + l::TAB_GAP + l::TAB_STAR_MARGIN_EM * l::TAB_TEXT;
            let size = l::TAB_ICON * l::TAB_STAR;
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
                    * l::TAB_ALPHA;
                for channel in &mut pixels[(y * width + area_left + x) * 4..][..3] {
                    let c = f32::from(*channel);
                    *channel = to_byte(c + alpha * (255.0 - c));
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
        view.px(l::TAB_ICON),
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

/// A square picture (`object-fit: cover`) with rounded corners, a circle when the radius is half its size.
pub struct Picture {
    center: (f32, f32),
    size: f32,
    radius: f32,
}

impl Picture {
    /// `area` and `radius` in CSS px.
    pub fn new(view: &View, area: Area, radius: f32) -> Picture {
        Picture {
            center: (
                view.px(area.center_x()),
                view.px(area.top + area.height / 2.0),
            ),
            size: view.px(area.width),
            radius: view.px(radius),
        }
    }

    fn round(&self) -> bool {
        2.0 * self.radius >= self.size
    }

    fn rect(&self) -> Option<Rect> {
        let half = self.size / 2.0;
        Rect::from_xywh(
            self.center.0 - half,
            self.center.1 - half,
            self.size,
            self.size,
        )
    }

    fn path(&self) -> Option<Path> {
        if self.round() {
            PathBuilder::from_circle(self.center.0, self.center.1, self.radius)
        } else {
            shapes::rounded_rect(self.rect()?, self.radius)
        }
    }

    /// Of device pixel (x, y), with the shape's centre moved by `offset`.
    fn coverage(&self, offset: (f32, f32), x: usize, y: usize) -> f32 {
        let center = (self.center.0 - offset.0, self.center.1 - offset.1);
        if self.round() {
            circle_coverage(center, self.radius, x, y)
        } else {
            let half = self.size / 2.0;
            Rect::from_xywh(center.0 - half, center.1 - half, self.size, self.size)
                .map_or(0.0, |rect| rounded_rect_coverage(rect, self.radius, x, y))
        }
    }

    /// Its box shadow (outside the shape only), then the image cropped to the shape; a grey shape without one.
    pub fn draw(&self, canvas: &mut Pixmap, image: Option<RgbaImage>, shadow: Option<&Shadow>) {
        self.draw_ringed(canvas, image, shadow, None);
    }

    /// With a ring of `spread` device px around it in `color` (a box shadow without blur, over the other).
    pub fn draw_ringed(
        &self,
        canvas: &mut Pixmap,
        image: Option<RgbaImage>,
        shadow: Option<&Shadow>,
        ring: Option<(f32, Rgb)>,
    ) {
        let Some(shape) = self.path() else {
            return;
        };
        let width = canvas.width() as usize;
        let scale = canvas.width() as f32 / l::WIDTH;
        if let Some(shadow) = shadow {
            let sigma = shadow.blur / 2.0 * scale;
            let mut soft = Soft::new(shape.bounds(), sigma, 4);
            soft.add(&shape, 1.0);
            soft.blur(sigma);
            soft.shade(
                canvas.data_mut(),
                width,
                shadow.y * scale,
                shadow.alpha,
                |x, y| 1.0 - self.coverage((0.0, 0.0), x, y),
            );
        }
        if let Some((spread, color)) = ring {
            let outer = Picture {
                center: self.center,
                size: self.size + 2.0 * spread,
                radius: self.radius + spread,
            };
            if let Some(bounds) = outer.rect().and_then(|rect| rect.round_out()) {
                let height = canvas.height() as usize;
                let pixels = canvas.data_mut();
                let color = [color.0, color.1, color.2, 255].map(f32::from);
                let rows =
                    bounds.top().max(0) as usize..(bounds.bottom().max(0) as usize).min(height);
                let columns =
                    bounds.left().max(0) as usize..(bounds.right().max(0) as usize).min(width);
                for y in rows {
                    for x in columns.clone() {
                        let amount = outer.coverage((0.0, 0.0), x, y)
                            * (1.0 - self.coverage((0.0, 0.0), x, y));
                        if amount <= 0.0 {
                            continue;
                        }
                        for (channel, value) in
                            pixels[(y * width + x) * 4..][..4].iter_mut().zip(color)
                        {
                            let c = f32::from(*channel);
                            *channel = to_byte(c + (value - c) * amount);
                        }
                    }
                }
            }
        }

        let Some(image) = image else {
            fill(canvas, &shape, Color::from_rgba8(60, 58, 70, 255));
            return;
        };
        let layer = cover_layer(image, self.center, self.size);
        let offset = (layer.left as f32, layer.top as f32);
        layer.draw(canvas.data_mut(), width, Blend::Over, |x, y| {
            self.coverage(offset, x, y)
        });
    }
}

/// The image premultiplied and centre-cropped to a `size` square around `center` (device px).
pub fn cover_layer(mut image: RgbaImage, center: (f32, f32), size: f32) -> Layer {
    images::premultiply(&mut image);
    let px = (size + 0.5).max(1.0) as usize;
    let region = Region::cover(image.width(), image.height(), px as u32, px as u32);
    let data = raster::resample(&image, image.width() as usize, 4, region, px, px);
    let half = px as f32 / 2.0;
    Layer {
        data,
        width: px,
        left: (center.0 - half + 0.5).floor() as i32,
        top: (center.1 - half + 0.5).floor() as i32,
    }
}

/// BeatLeader's avatar effect, recoloured by CSS filters and added (plus-lighter) over the avatar.
pub fn draw_effect(
    canvas: &mut Pixmap,
    view: &View,
    bytes: &[u8],
    hue_degrees: f32,
    saturation: f32,
) {
    let Some(mut image) = images::decode(bytes) else {
        return;
    };
    images::hue_and_saturation(&mut image, hue_degrees, saturation);
    let area = l::EFFECT;
    let center = (
        view.px(area.center_x()),
        view.px(area.top + area.height / 2.0),
    );
    let layer = cover_layer(image, center, view.px(area.width));
    let width = canvas.width() as usize;
    layer.draw(canvas.data_mut(), width, Blend::Plus, |_, _| 1.0);
}

/// The sizes of a kind of chip.
pub struct ChipStyle {
    pub height: f32,
    pub pad: f32,
    pub radius: f32,
    pub text: f32,
    pub gap: f32,
    pub icon: f32,
}

/// `.chip`.
pub const CHIP: ChipStyle = ChipStyle {
    height: l::CHIP_HEIGHT,
    pad: l::CHIP_PAD,
    radius: l::CHIP_RADIUS,
    text: l::CHIP_TEXT,
    gap: l::CHIP_GAP,
    icon: l::CHIP_ICON,
};

pub enum ChipFill {
    /// `.chip`: frosted glass.
    Frost,
    /// `.chip.dark`.
    Dark,
    /// `.chip.diff`: the difficulty's colour; `off` for one present but not shown.
    Difficulty { color: Rgb, off: bool },
    /// The replay card's `.chip.fc`: frosted glass under gold, dark text.
    Gold,
}

pub enum ChipIcon {
    Podium,
    Shape(Icon),
}

pub struct Chip {
    style: &'static ChipStyle,
    fill: ChipFill,
    icon: Option<ChipIcon>,
    label: Line,
    star: bool,
    pub width: f32,
}

impl Chip {
    pub fn new(
        fonts: &FontSet,
        style: &'static ChipStyle,
        fill: ChipFill,
        icon: Option<ChipIcon>,
        text: &str,
        star: bool,
    ) -> Chip {
        let label = Line {
            shaped: fonts.shape(text, Family::Text).spaced(l::CHIP_TRACKING_EM),
            size: style.text,
        };
        let icon_width = icon
            .as_ref()
            .map_or(0.0, |icon| Chip::icon_box(style, icon).1 + style.gap);
        let star_width = if star {
            style.gap + l::DIFF_STAR_MARGIN + l::DIFF_STAR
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
                let size = style.icon * l::MAP_ICON_SCALE;
                (size, size + 2.0 * l::MAP_ICON_MARGIN)
            }
            _ => (style.icon, style.icon),
        }
    }

    pub fn draw(&self, canvas: &mut Pixmap, view: &View, fonts: &FontSet, left: f32, top: f32) {
        let style = self.style;
        let Some(rect) = css_rect(view, left, top, self.width, style.height) else {
            return;
        };
        let radius = view.px(style.radius);
        let Some(shape) = shapes::rounded_rect(rect, radius) else {
            return;
        };
        let width = canvas.width() as usize;
        let off = matches!(self.fill, ChipFill::Difficulty { off: true, .. });
        if !off {
            let shadow = &l::CHIP_SHADOW;
            let sigma = view.px(shadow.blur / 2.0);
            let mut soft = Soft::new(rect, sigma, 1);
            soft.add(&shape, 1.0);
            soft.blur(sigma);
            soft.shade(
                canvas.data_mut(),
                width,
                view.px(shadow.y),
                shadow.alpha,
                |x, y| 1.0 - rounded_rect_coverage(rect, radius, x, y),
            );
        }

        let fill_color = match self.fill {
            ChipFill::Frost => {
                frost(canvas, view, rect, radius);
                Color::from_rgba(1.0, 1.0, 1.0, l::CHIP_FILL)
            }
            ChipFill::Gold => {
                frost(canvas, view, rect, radius);
                Some(rgba(l::FC_FILL.0, l::FC_FILL.1))
            }
            ChipFill::Dark => Color::from_rgba(0.0, 0.0, 0.0, l::CONTEXT_FILL),
            ChipFill::Difficulty { color, off: false } => Some(rgba(color, l::DIFF_FILL)),
            ChipFill::Difficulty { color, off: true } => {
                // color-mix(in srgb, colour 26 %, rgb(0 0 0 / 0.2)): premultiplied
                let alpha = l::DIFF_OFF_MIX + (1.0 - l::DIFF_OFF_MIX) * l::DIFF_OFF_BACK;
                let k = l::DIFF_OFF_MIX / alpha;
                Color::from_rgba(
                    f32::from(color.0) / 255.0 * k,
                    f32::from(color.1) / 255.0 * k,
                    f32::from(color.2) / 255.0 * k,
                    alpha,
                )
            }
        };
        if let Some(color) = fill_color {
            fill(canvas, &shape, color);
        }
        let ink = if off { l::DIFF_OFF_TEXT } else { 1.0 };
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
                fill(
                    canvas,
                    &path,
                    Color::from_rgba(1.0, 1.0, 1.0, ink).unwrap_or(Color::WHITE),
                );
            }
            x += room + style.gap;
        }
        let baseline = baseline_px(
            fonts,
            view,
            Family::Text,
            style.text,
            top + (style.height - style.text) / 2.0,
            style.text,
            0.0,
        );
        let mut text = Text::new(fonts, view, &[]);
        if matches!(self.fill, ChipFill::Gold) {
            text = text.colored(l::FC_TEXT);
        }
        text.push(&self.label, x, baseline, ink);
        text.draw(canvas);
        if self.star {
            let x = x + self.label.width() + style.gap + l::DIFF_STAR_MARGIN;
            let star_top = top + (style.height - l::DIFF_STAR) / 2.0;
            if let Some(path) = shapes::star(view.px(x), view.px(star_top), view.px(l::DIFF_STAR)) {
                fill(
                    canvas,
                    &path,
                    Color::from_rgba(1.0, 1.0, 1.0, ink).unwrap_or(Color::WHITE),
                );
            }
        }
    }
}

/// `display: flex; flex-wrap: wrap; justify-content: center; gap`: the chips in rows of at most `width` CSS px, each
/// row centred, from `top`; returns their height.
pub fn draw_chip_rows(
    canvas: &mut Pixmap,
    view: &View,
    fonts: &FontSet,
    chips: &[Chip],
    (left, top, width): (f32, f32, f32),
    gap: f32,
) -> f32 {
    let rows = chip_rows(chips, width, gap);
    let mut y = top;
    for (index, row) in rows.iter().enumerate() {
        if index > 0 {
            y += gap;
        }
        let row_width =
            row.iter().map(|chip| chip.width).sum::<f32>() + gap * (row.len() - 1) as f32;
        let mut x = left + (width - row_width) / 2.0;
        let height = row.iter().map(|chip| chip.style.height).fold(0.0, f32::max);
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
    y - top
}

/// The height chip rows take.
pub fn chip_rows_height(chips: &[Chip], width: f32, gap: f32) -> f32 {
    let rows = chip_rows(chips, width, gap);
    rows.iter()
        .map(|row| row.iter().map(|chip| chip.style.height).fold(0.0, f32::max))
        .sum::<f32>()
        + gap * rows.len().saturating_sub(1) as f32
}

fn chip_rows(chips: &[Chip], width: f32, gap: f32) -> Vec<Vec<&Chip>> {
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
    rows
}

/// The chip's `backdrop-filter: blur() saturate()`: what is under it, blurred within its box and saturated.
fn frost(canvas: &mut Pixmap, view: &View, rect: Rect, radius: f32) {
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
    raster::blur(&mut backdrop, width, 3, view.px(l::CHIP_BACKDROP_BLUR));
    let saturate = images::saturate(l::CHIP_BACKDROP_SATURATE);
    for y in y0..y1 {
        for x in x0..x1 {
            let coverage = rounded_rect_coverage(rect, radius, x, y);
            if coverage == 0.0 {
                continue;
            }
            let source = &backdrop[((y - y0) * width + x - x0) * 3..][..3];
            let filtered = images::apply(
                &saturate,
                [source[0], source[1], source[2]].map(|c| f32::from(c) / 255.0),
            );
            let pixel = &mut pixels[(y * canvas_width + x) * 4..][..3];
            for (channel, value) in pixel.iter_mut().zip(filtered) {
                let current = f32::from(*channel);
                *channel = to_byte(current + (value * 255.0 - current) * coverage);
            }
        }
    }
}

/// `.kicker`: an optional icon and a small caps label in a flex row, centred on `center_x` at `top` (CSS px).
pub struct Kicker {
    icon: Option<Icon>,
    label: Line,
    pub width: f32,
}

impl Kicker {
    pub fn new(fonts: &FontSet, icon: Option<Icon>, text: &str) -> Kicker {
        let label = Line {
            shaped: fonts
                .shape(&text.to_uppercase(), Family::Text)
                .spaced(l::KICKER_TRACKING_EM),
            size: l::KICKER_TEXT,
        };
        let icon_width = icon.map_or(0.0, |_| l::KICKER_ICON + l::KICKER_GAP);
        Kicker {
            width: icon_width + label.width(),
            icon,
            label,
        }
    }

    pub fn height() -> f32 {
        (l::KICKER_TEXT * l::LINE).max(l::KICKER_ICON)
    }

    pub fn draw(&self, canvas: &mut Pixmap, view: &View, fonts: &FontSet, center_x: f32, top: f32) {
        let height = Kicker::height();
        let mut x = center_x - self.width / 2.0;
        let mut text = Text::new(fonts, view, &l::SMALL_SHADOWS);
        if let Some(icon) = self.icon {
            let icon_top = top + (height - l::KICKER_ICON) / 2.0;
            if let Some(path) =
                shapes::icon(icon, view.px(x), view.px(icon_top), view.px(l::KICKER_ICON))
            {
                text.push_shape(path, l::KICKER_ALPHA);
            }
            x += l::KICKER_ICON + l::KICKER_GAP;
        }
        let line_height = l::KICKER_TEXT * l::LINE;
        let baseline = baseline_px(
            fonts,
            view,
            Family::Text,
            l::KICKER_TEXT,
            top + (height - line_height) / 2.0,
            line_height,
            0.0,
        );
        text.push(&self.label, x, baseline, l::KICKER_ALPHA);
        text.draw(canvas);
    }
}
