use image::RgbaImage;
use tiny_skia::{Color, FillRule, Mask, Paint, Path, PathBuilder, Pixmap, Rect, Transform};

use crate::background;
use crate::fonts::{Family, FontSet};
use crate::images;
use crate::layout::{self as l, View};
use crate::raster::{self, to_byte, Blend, Coverage, Layer, Region, Soft};
use crate::score::Card;
use crate::shapes;
use crate::text::{self, Line};

include!(concat!(env!("OUT_DIR"), "/characteristics.rs"));

pub const MIN_WIDTH: u32 = 256;
pub const MAX_WIDTH: u32 = 2400;

pub struct CardImages<'a> {
    pub cover: Option<&'a [u8]>,
    pub avatar: Option<&'a [u8]>,
    pub effect: Option<&'a [u8]>,
}

#[derive(Debug)]
pub enum RenderError {
    Canvas,
    Png(String),
}

impl std::fmt::Display for RenderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RenderError::Canvas => write!(f, "the card's canvas could not be created"),
            RenderError::Png(error) => write!(f, "PNG encoding failed: {error}"),
        }
    }
}

impl std::error::Error for RenderError {}

/// The card as a PNG, `width` px wide (BeatLeader's 512 x 268 proportions).
pub fn render(
    card: &Card,
    images: &CardImages,
    fonts: &FontSet,
    width: u32,
) -> Result<Vec<u8>, RenderError> {
    let pixmap = draw(card, images, fonts, width).ok_or(RenderError::Canvas)?;
    encode_png(&pixmap).map_err(|error| RenderError::Png(error.to_string()))
}

/// Straight-alpha RGBA, deflated with png's fast mode (tiny-skia's `encode_png` takes several times longer).
pub fn encode_png(pixmap: &Pixmap) -> Result<Vec<u8>, png::EncodingError> {
    let mut data = pixmap.data().to_vec();
    for pixel in data.as_chunks_mut::<4>().0 {
        let alpha = u16::from(pixel[3]);
        if alpha != 0 && alpha != 255 {
            for channel in &mut pixel[..3] {
                *channel = ((u16::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
            }
        }
    }
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, pixmap.width(), pixmap.height());
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&data)?;
    writer.finish()?;
    Ok(png)
}

/// Layered as the page stacks them: the body (panel, carve, frame), the difficulty tab, the avatar and its effect, the
/// texts and the chips, all inside the card's rounded corners.
pub fn draw(card: &Card, images: &CardImages, fonts: &FontSet, width: u32) -> Option<Pixmap> {
    let view = View::new(width.clamp(MIN_WIDTH, MAX_WIDTH));
    let mut canvas = Pixmap::new(view.width, view.height)?;

    let tab = Tab::new(card, fonts);
    let panel = fill_mask(
        &view,
        &shapes::panel(view.css_height(), tab.notch_width(), tab.height)?,
    )?;
    let logo = fill_mask(&view, &shapes::logo()?)?;
    let cover = images.cover.and_then(images::decode_rgb);
    background::draw(
        &mut canvas,
        &view,
        cover.as_ref(),
        card.left_color,
        card.right_color,
        &panel,
        &logo,
    );
    tab.draw(&mut canvas, &view, card, fonts);

    let avatar = Avatar::new(&view);
    avatar.draw(&mut canvas, images.avatar);
    if let (Some(effect), Some(bytes)) = (&card.effect, images.effect) {
        draw_effect(
            &mut canvas,
            &view,
            bytes,
            effect.hue_degrees,
            effect.saturation,
        );
    }
    for text in [
        name(card, fonts, &view),
        accuracy(card, fonts, &view),
        rank(card, fonts, &view),
    ] {
        text.draw(&mut canvas);
    }
    draw_chips(&mut canvas, &view, card, fonts);
    song(card, fonts, &view).draw(&mut canvas);
    clip_corners(&mut canvas, &view);
    Some(canvas)
}

/// The coverage of a path in CSS px.
fn fill_mask(view: &View, path: &Path) -> Option<Mask> {
    let mut mask = Mask::new(view.width, view.height)?;
    mask.fill_path(
        path,
        FillRule::Winding,
        true,
        Transform::from_scale(view.scale, view.scale),
    );
    Some(mask)
}

fn fill(canvas: &mut Pixmap, path: &Path, color: Color) {
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(color);
    canvas.fill_path(path, &paint, FillRule::Winding, Transform::identity(), None);
}

/// White glyphs at `opacity` over the opaque canvas, through Chrome's glyph `gamma`.
fn fill_glyphs(canvas: &mut Pixmap, path: &Path, opacity: f32, gamma: &[u8; 256]) {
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
            for channel in &mut pixel[..3] {
                let c = f32::from(*channel);
                *channel = to_byte(c + alpha * (255.0 - c));
            }
        }
    }
}

/// The page's fixed2(): rounded half up to hundredths.
fn fixed2(value: f64) -> String {
    format!("{:.2}", (value * 100.0).round() / 100.0)
}

/// The coverage of the device pixel (x, y) by a circle.
fn circle_coverage(center: (f32, f32), radius: f32, x: usize, y: usize) -> f32 {
    let (dx, dy) = (x as f32 + 0.5 - center.0, y as f32 + 0.5 - center.1);
    (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0)
}

/// The coverage of the device pixel (x, y) by a rounded rectangle.
fn rounded_rect_coverage(rect: Rect, radius: f32, x: usize, y: usize) -> f32 {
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
fn baseline_px(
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
    .floor()
}

fn css_rect(view: &View, left: f32, top: f32, width: f32, height: f32) -> Option<Rect> {
    Rect::from_xywh(view.px(left), view.px(top), view.px(width), view.px(height))
}

/// The difficulty tab in the frame's top right corner: the characteristic's icon, the difficulty and stars in
/// translucent white.
struct Tab {
    label: Line,
    stars: bool,
    width: f32,
    height: f32,
}

impl Tab {
    fn new(card: &Card, fonts: &FontSet) -> Tab {
        let text = match card.stars {
            Some(stars) => format!("{} {}", card.difficulty, fixed2(stars)),
            None => card.difficulty.clone(),
        };
        let label = Line::new(fonts, &text, Family::Tab, l::TAB_TEXT);
        let stars = card.stars.is_some();
        let star = if stars {
            l::TAB_GAP + l::TAB_STAR_MARGIN_EM * l::TAB_TEXT + l::TAB_ICON * l::TAB_STAR
        } else {
            0.0
        };
        Tab {
            width: 2.0 * (l::TAB_PAD + 2.0) + l::TAB_ICON + l::TAB_GAP + label.width() + star,
            height: (l::FRAME + l::TAB_BELOW_FRAME).max(l::TAB_ICON + 2.0 * l::TAB_PAD),
            label,
            stars,
        }
    }

    /// The tab's offsetWidth: Blink snaps a box at a fractional left edge to whole px.
    fn notch_width(&self) -> f32 {
        l::WIDTH - (l::WIDTH - self.width).round()
    }

    fn draw(&self, canvas: &mut Pixmap, view: &View, card: &Card, fonts: &FontSet) {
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
        let stem = bsr_shell_play::preview::characteristic_icon(&card.characteristic)
            .unwrap_or("standard");
        add_icon(
            &mut coverage,
            view,
            stem,
            (x, (self.height - l::TAB_ICON) / 2.0),
            area_left,
        );
        x += l::TAB_ICON + l::TAB_GAP;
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
        if self.stars {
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

/// The characteristic's icon (`top_left` and size TAB_ICON in CSS px) added to a coverage mask starting at device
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

struct Avatar {
    center: (f32, f32),
    radius: f32,
}

impl Avatar {
    fn new(view: &View) -> Avatar {
        let area = l::AVATAR;
        Avatar {
            center: (
                view.px(area.center_x()),
                view.px(area.top + area.height / 2.0),
            ),
            radius: view.px(area.width / 2.0),
        }
    }

    fn circle(&self) -> Option<Path> {
        PathBuilder::from_circle(self.center.0, self.center.1, self.radius)
    }

    /// Its box shadow (outside the circle only), then the image cropped to the circle; a grey circle without one.
    fn draw(&self, canvas: &mut Pixmap, bytes: Option<&[u8]>) {
        let Some(circle) = self.circle() else {
            return;
        };
        let scale = canvas.width() as f32 / l::WIDTH;
        let shadow = &l::AVATAR_SHADOW;
        let sigma = shadow.blur / 2.0 * scale;
        let mut soft = Soft::new(circle.bounds(), sigma, 4);
        soft.add(&circle, 1.0);
        soft.blur(sigma);
        let width = canvas.width() as usize;
        soft.shade(
            canvas.data_mut(),
            width,
            shadow.y * scale,
            shadow.alpha,
            |x, y| 1.0 - circle_coverage(self.center, self.radius, x, y),
        );

        let Some(image) = bytes.and_then(images::decode) else {
            fill(canvas, &circle, Color::from_rgba8(60, 58, 70, 255));
            return;
        };
        let layer = cover_layer(image, self.center, 2.0 * self.radius);
        let center = (
            self.center.0 - layer.left as f32,
            self.center.1 - layer.top as f32,
        );
        layer.draw(canvas.data_mut(), width, Blend::Over, |x, y| {
            circle_coverage(center, self.radius, x, y)
        });
    }
}

/// The image premultiplied and centre-cropped to a `size` square around `center` (device px).
fn cover_layer(mut image: RgbaImage, center: (f32, f32), size: f32) -> Layer {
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
fn draw_effect(canvas: &mut Pixmap, view: &View, bytes: &[u8], hue_degrees: f32, saturation: f32) {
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

/// A text element: its runs' outlines in device px with their opacities, under the page's two text shadows.
struct Text<'a> {
    fonts: &'a FontSet,
    view: View,
    inks: Vec<(Path, f32)>,
}

impl<'a> Text<'a> {
    fn new(fonts: &'a FontSet, view: &View) -> Text<'a> {
        Text {
            fonts,
            view: *view,
            inks: Vec::new(),
        }
    }

    /// `line` with its pen at `x` CSS px on the `baseline` (device px).
    fn push(&mut self, line: &Line, x: f32, baseline: f32, opacity: f32) {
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
            self.inks.push((path, opacity));
        }
    }

    fn draw(&self, canvas: &mut Pixmap) {
        let Some(bounds) = self
            .inks
            .iter()
            .map(|(path, _)| path.bounds())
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
        for shadow in l::TEXT_SHADOWS.iter().rev() {
            let sigma = self.view.px(shadow.blur / 2.0);
            let mut soft = Soft::new(bounds, sigma, if shadow.blur >= 8.0 { 4 } else { 1 });
            for (path, opacity) in &self.inks {
                soft.add(path, *opacity);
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
        let gamma = raster::glyph_gamma([1.0; 3]);
        for (path, opacity) in &self.inks {
            fill_glyphs(canvas, path, *opacity, &gamma);
        }
    }
}

/// The player's name over the avatar: as large as fits, else cut with an ellipsis.
fn name<'a>(card: &Card, fonts: &'a FontSet, view: &View) -> Text<'a> {
    let area = l::NAME;
    let width = fonts.shape(&card.player_name, Family::Text).width;
    let (size, fits) = text::fit_size(width, area.width, l::NAME_SIZES);
    let line = text::ellipsized(fonts, &card.player_name, Family::Text, size, area.width);
    let box_width = if fits { line.width() } else { area.width };
    let line_height = l::NAME_LINE * size;
    let top = area.top + (area.height - line_height) / 2.0;
    let mut text = Text::new(fonts, view);
    text.push(
        &line,
        area.center_x() - box_width / 2.0,
        baseline_px(fonts, view, Family::Text, size, top, line_height, 0.0),
        1.0,
    );
    text
}

fn accuracy<'a>(card: &Card, fonts: &'a FontSet, view: &View) -> Text<'a> {
    let area = l::ACCURACY;
    let shaped = fonts.shape(
        &format!("{}%", fixed2(card.accuracy * 100.0)),
        Family::Numbers,
    );
    let (size, _) = text::fit_size(shaped.width, area.width, l::ACCURACY_SIZES);
    let line = Line { shaped, size };
    let mut text = Text::new(fonts, view);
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
            l::NUMBER_NUDGE_EM,
        ),
        1.0,
    );
    text
}

/// "#rank • pp" with a smaller, fainter "pp" (a flex row aligned on the baseline), or "#rank" alone without pp.
fn rank<'a>(card: &Card, fonts: &'a FontSet, view: &View) -> Text<'a> {
    let area = l::RANK;
    let shape = |text: &str| fonts.shape(text, Family::Numbers);
    let rank = shape(&format!("#{}", card.rank));
    let pp = (card.pp > 0.0).then(|| (shape("\u{2022}"), shape(&fixed2(card.pp)), shape("pp")));
    // widths in ems of the row's font size
    let width = rank.width
        + pp.as_ref().map_or(0.0, |(sep, number, unit)| {
            2.0 * l::SEP_MARGIN_EM
                + sep.width
                + number.width
                + l::UNIT_SCALE * (l::UNIT_MARGIN_EM + unit.width)
        });
    let (size, _) = text::fit_size(width, area.width, l::RANK_SIZES);
    let unit_size = l::UNIT_SCALE * size;
    // the row's height and baseline from its items' line boxes, device px
    let (size_px, unit_px) = (view.px(size), view.px(unit_size));
    let above = fonts.baseline(Family::Numbers, size_px, size_px);
    let unit_above = fonts.baseline(Family::Numbers, unit_px, unit_px);
    let (ascent, descent) = if pp.is_some() {
        (
            above.max(unit_above),
            (size_px - above).max(unit_px - unit_above),
        )
    } else {
        (above, size_px - above)
    };
    let top = view.px(area.top) + (view.px(area.height) - (ascent + descent)) / 2.0;
    let baseline = (top + ascent + l::NUMBER_NUDGE_EM * size_px).floor();

    let mut text = Text::new(fonts, view);
    let mut x = area.center_x() - width * size / 2.0;
    let rank = Line { shaped: rank, size };
    text.push(&rank, x, baseline, 1.0);
    x += rank.width();
    if let Some((sep, number, unit)) = pp {
        x += l::SEP_MARGIN_EM * size;
        let sep = Line { shaped: sep, size };
        text.push(&sep, x, baseline, l::SEP_OPACITY);
        x += sep.width() + l::SEP_MARGIN_EM * size;
        let number = Line {
            shaped: number,
            size,
        };
        text.push(&number, x, baseline, 1.0);
        x += number.width() + l::UNIT_MARGIN_EM * unit_size;
        let unit = Line {
            shaped: unit,
            size: unit_size,
        };
        text.push(&unit, x, baseline, l::UNIT_OPACITY);
    }
    text
}

/// The song's name along the bottom: one line as large as fits, else two smaller lines.
fn song<'a>(card: &Card, fonts: &'a FontSet, view: &View) -> Text<'a> {
    let area = l::SONG;
    let shaped = fonts.shape(&card.song_name, Family::Text);
    let (size, fits) = text::fit_size(shaped.width, l::SONG_FIT_WIDTH, l::SONG_SIZES);
    let (lines, size) = if fits {
        (vec![Line { shaped, size }], size)
    } else {
        let size = l::SONG_TWO_LINES;
        (
            text::clamped(fonts, &card.song_name, Family::Text, size, area.width),
            size,
        )
    };
    let line_height = l::SONG_LINE * size;
    let top = area.top + (area.height - line_height * lines.len() as f32) / 2.0;
    let mut text = Text::new(fonts, view);
    for (i, line) in lines.iter().enumerate() {
        let line_top = top + i as f32 * line_height;
        text.push(
            line,
            area.center_x() - line.width() / 2.0,
            baseline_px(fonts, view, Family::Text, size, line_top, line_height, 0.0),
            1.0,
        );
    }
    text
}

struct Chip {
    label: Line,
    context: bool,
    width: f32,
}

/// The modifiers (frosted glass chips) and the leaderboard context (a dark chip with a podium), centred in rows.
fn draw_chips(canvas: &mut Pixmap, view: &View, card: &Card, fonts: &FontSet) {
    let chip = |text: &str, context: bool| {
        let label = Line {
            shaped: fonts.shape(text, Family::Text).spaced(l::CHIP_TRACKING_EM),
            size: l::CHIP_TEXT,
        };
        let icon = if context {
            l::CHIP_ICON + l::CHIP_GAP
        } else {
            0.0
        };
        Chip {
            width: 2.0 * l::CHIP_PAD + icon + label.width(),
            label,
            context,
        }
    };
    let chips: Vec<Chip> = card
        .badges
        .iter()
        .map(|badge| chip(badge, false))
        .chain(card.context.map(|context| chip(context, true)))
        .collect();
    let mut rows: Vec<Vec<&Chip>> = Vec::new();
    let mut row_width = 0.0;
    for chip in &chips {
        match rows.last_mut() {
            Some(row) if row_width + l::CHIPS_GAP + chip.width <= l::CHIPS_WIDTH => {
                row_width += l::CHIPS_GAP + chip.width;
                row.push(chip);
            }
            _ => {
                row_width = chip.width;
                rows.push(vec![chip]);
            }
        }
    }
    for (index, row) in rows.iter().enumerate() {
        let width =
            row.iter().map(|chip| chip.width).sum::<f32>() + l::CHIPS_GAP * (row.len() - 1) as f32;
        let top = l::CHIPS_TOP + index as f32 * (l::CHIP_HEIGHT + l::CHIPS_GAP);
        let mut x = l::CHIPS_LEFT + (l::CHIPS_WIDTH - width) / 2.0;
        let baseline = baseline_px(
            fonts,
            view,
            Family::Text,
            l::CHIP_TEXT,
            top + (l::CHIP_HEIGHT - l::CHIP_TEXT) / 2.0,
            l::CHIP_TEXT,
            0.0,
        );
        for chip in row {
            draw_chip(canvas, view, fonts, chip, x, top, baseline);
            x += chip.width + l::CHIPS_GAP;
        }
    }
}

fn draw_chip(
    canvas: &mut Pixmap,
    view: &View,
    fonts: &FontSet,
    chip: &Chip,
    left: f32,
    top: f32,
    baseline: f32,
) {
    let Some(rect) = css_rect(view, left, top, chip.width, l::CHIP_HEIGHT) else {
        return;
    };
    let radius = view.px(l::CHIP_RADIUS);
    let Some(shape) = shapes::rounded_rect(rect, radius) else {
        return;
    };
    let width = canvas.width() as usize;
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

    let fill_color = if chip.context {
        Color::from_rgba(0.0, 0.0, 0.0, l::CONTEXT_FILL)
    } else {
        frost(canvas, view, rect, radius);
        Color::from_rgba(1.0, 1.0, 1.0, l::CHIP_FILL)
    };
    if let Some(color) = fill_color {
        fill(canvas, &shape, color);
    }
    let mut x = left + l::CHIP_PAD;
    if chip.context {
        let icon_top = top + (l::CHIP_HEIGHT - l::CHIP_ICON) / 2.0;
        if let Some(icon) = shapes::podium(view.px(x), view.px(icon_top), view.px(l::CHIP_ICON)) {
            fill(canvas, &icon, Color::WHITE);
        }
        x += l::CHIP_ICON + l::CHIP_GAP;
    }
    let mut text = Text::new(fonts, view);
    text.push(&chip.label, x, baseline, 1.0);
    let gamma = raster::glyph_gamma([1.0; 3]);
    for (path, _) in &text.inks {
        fill_glyphs(canvas, path, 1.0, &gamma);
    }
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

/// The card's rounded corners: clears what lies outside them.
fn clip_corners(canvas: &mut Pixmap, view: &View) {
    let radius = view.px(l::RADIUS);
    let size = radius.ceil() as usize + 1;
    let (width, height) = (view.width as usize, view.height as usize);
    let (right, bottom) = (width as f32 - radius, height as f32 - radius);
    // the circle's centre, which way the corner lies from it and the corner's square
    let corners = [
        (radius, radius, -1.0, -1.0, 0, 0),
        (right, radius, 1.0, -1.0, width - size, 0),
        (radius, bottom, -1.0, 1.0, 0, height - size),
        (right, bottom, 1.0, 1.0, width - size, height - size),
    ];
    let pixels = canvas.data_mut();
    for (cx, cy, dx, dy, left, top) in corners {
        for y in top..top + size {
            for x in left..left + size {
                if (x as f32 + 0.5 - cx) * dx <= 0.0 || (y as f32 + 0.5 - cy) * dy <= 0.0 {
                    continue;
                }
                let coverage = circle_coverage((cx, cy), radius, x, y);
                if coverage < 1.0 {
                    for channel in &mut pixels[(y * width + x) * 4..][..4] {
                        *channel = to_byte(f32::from(*channel) * coverage);
                    }
                }
            }
        }
    }
}
