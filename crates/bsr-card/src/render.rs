use image::RgbaImage;
use tiny_skia::{
    Color, FillRule, LineJoin, Mask, Paint, Path, PathBuilder, Pixmap, Rect, Stroke, Transform,
};

use crate::background::{self, Shadow};
use crate::fonts::{Family, FontSet};
use crate::images;
use crate::layout::{self as l, Size};
use crate::raster::{self, Blend, Layer, Region};
use crate::score::{Card, Rgb};
use crate::shapes::{self, Corners, Panel};
use crate::text::{self, Fit, Line};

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

pub fn draw(card: &Card, images: &CardImages, fonts: &FontSet, width: u32) -> Option<Pixmap> {
    let (width, height) = Size::from_width(width.clamp(MIN_WIDTH, MAX_WIDTH));
    let size = Size {
        width: width as f32,
        height: height as f32,
    };
    let mut canvas = Pixmap::new(width, height)?;

    let tab = Tab::new(card, fonts, size);
    let panel = panel(size, tab.left);
    let avatar = Avatar::new(size);
    let inks = text_inks(card, fonts, size);

    let mut shadow = Shadow::new(width, height, size.h(l::SHADOW_OFFSET_H))?;
    shadow.add(&avatar.circle()?);
    for ink in &inks {
        shadow.add(&ink.path);
    }
    shadow.blur(size.h(l::SHADOW_BLUR_H));
    let cover = images.cover.and_then(images::decode_rgb);
    let fields = background::fields(
        size,
        cover.as_ref(),
        card.left_color,
        card.right_color,
        &panel,
    );
    let (outline, inside) = body_masks(size, &panel)?;
    background::composite(&mut canvas, &fields, &outline, &inside, &shadow);

    avatar.draw(&mut canvas, images.avatar);
    if let (Some(effect), Some(bytes)) = (&card.effect, images.effect) {
        avatar.draw_effect(&mut canvas, bytes, effect.hue_degrees, effect.saturation);
    }
    for ink in &inks {
        fill(&mut canvas, &ink.path, ink.color);
    }
    draw_pills(&mut canvas, card, fonts, size);
    tab.draw(&mut canvas, card, fonts, size);
    Some(canvas)
}

fn panel(size: Size, tab_left: f32) -> Panel {
    let frame = size.w(l::FRAME_W);
    Panel {
        rect: Rect::from_ltrb(frame, frame, size.width - frame, size.height - frame).unwrap(),
        radius: size.w(l::PANEL_RADIUS_W),
        tab_left,
        tab_bottom: size.h(l::TAB_HEIGHT_H),
        tab_corner: size.h(l::TAB_CORNER_H),
        fillet: size.h(l::PANEL_FILLET_H),
    }
}

/// The coverage of the card's rounded outline and of the panel inside the frame.
fn body_masks(size: Size, panel: &Panel) -> Option<(Mask, Mask)> {
    let (width, height) = (size.width as u32, size.height as u32);
    let card_rect = Rect::from_xywh(0.0, 0.0, size.width, size.height)?;
    let outer = shapes::rounded_rect(card_rect, Corners::all(size.w(l::OUTER_RADIUS_W)))?;
    let mut outline = Mask::new(width, height)?;
    outline.fill_path(&outer, FillRule::Winding, true, Transform::identity());
    let mut path = PathBuilder::new();
    panel.push(&mut path);
    let mut inside = Mask::new(width, height)?;
    inside.fill_path(
        &path.finish()?,
        FillRule::Winding,
        true,
        Transform::identity(),
    );
    Some((outline, inside))
}

fn fill(canvas: &mut Pixmap, path: &Path, color: Color) {
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(color);
    canvas.fill_path(path, &paint, FillRule::Winding, Transform::identity(), None);
}

/// A tab or pill label, spread for `fill_label`'s heavier outlines.
fn label(fonts: &FontSet, text: &str, size: f32) -> Line {
    Line {
        shaped: fonts
            .shape(text, Family::Text)
            .tracked(l::LABEL_TRACKING_EM),
        size,
    }
}

fn fill_label(canvas: &mut Pixmap, path: &Path, color: Color, size: f32) {
    fill(canvas, path, color);
    let mut paint = Paint {
        anti_alias: true,
        ..Paint::default()
    };
    paint.set_color(color);
    let stroke = Stroke {
        width: l::LABEL_BOLDEN_EM * size,
        line_join: LineJoin::Round,
        ..Stroke::default()
    };
    canvas.stroke_path(path, &paint, &stroke, Transform::identity(), None);
}

fn white(alpha: f32) -> Color {
    Color::from_rgba(1.0, 1.0, 1.0, alpha).unwrap_or(Color::WHITE)
}

/// A text or mark drawn in one colour, with a shadow.
struct Ink {
    path: Path,
    color: Color,
}

struct Placed<'a> {
    fonts: &'a FontSet,
    inks: Vec<Ink>,
}

impl Placed<'_> {
    fn line(&mut self, line: &Line, family: Family, left: f32, cap_center: f32, color: Color) {
        let baseline = cap_center + self.fonts.cap_height(family) * line.size / 2.0;
        self.line_at_baseline(line, left, baseline, color);
    }

    fn line_at_baseline(&mut self, line: &Line, left: f32, baseline: f32, color: Color) {
        if line.shaped.is_empty() {
            return;
        }
        let mut path = PathBuilder::new();
        line.shaped
            .append_to(self.fonts, &mut path, left, baseline, line.size);
        if let Some(path) = path.finish() {
            self.inks.push(Ink { path, color });
        }
    }

    fn centered(&mut self, line: &Line, family: Family, center: f32, cap_center: f32) {
        self.line(
            line,
            family,
            center - line.width() / 2.0,
            cap_center,
            Color::WHITE,
        );
    }
}

fn text_inks(card: &Card, fonts: &FontSet, size: Size) -> Vec<Ink> {
    let mut placed = Placed {
        fonts,
        inks: Vec::new(),
    };

    let name = text::fit_or_ellipsize(
        fonts,
        &card.player_name,
        Family::Text,
        &Fit {
            max_width: size.w(l::NAME_WIDTH_W),
            max_size: size.h(l::NAME_MAX_TEXT_H),
            min_size: size.h(l::NAME_MIN_TEXT_H),
        },
    );
    placed.centered(
        &name,
        Family::Text,
        size.w(l::AVATAR_X_W),
        size.h(l::NAME_Y_H),
    );

    let numbers_cap = fonts.cap_height(Family::Numbers);
    let stats_x = size.w(l::STATS_X_W);
    let accuracy = Line {
        shaped: fonts.shape(&format!("{:.2}%", card.accuracy * 100.0), Family::Numbers),
        size: size.h(l::ACCURACY_CAP_H) / numbers_cap,
    };
    placed.centered(&accuracy, Family::Numbers, stats_x, size.h(l::ACCURACY_Y_H));
    rank_line(&mut placed, card, size);

    let song_center = size.h(l::SONG_Y_H);
    let single = text::fit(
        fonts,
        &card.song_name,
        Family::Text,
        &Fit {
            max_width: size.w(l::SONG_WIDTH_W),
            max_size: size.h(l::SONG_MAX_TEXT_H),
            min_size: size.h(l::SONG_MIN_TEXT_H),
        },
    );
    match single {
        Some(line) => placed.centered(&line, Family::Text, size.w(0.5), song_center),
        None => {
            let (first, second) = text::two_lines(
                fonts,
                &card.song_name,
                Family::Text,
                size.h(l::SONG_TWO_LINE_TEXT_H),
                size.w(l::SONG_TWO_LINE_WIDTH_W),
            );
            let gap = size.h(l::SONG_LINE_GAP_H) / 2.0;
            placed.centered(&first, Family::Text, size.w(0.5), song_center - gap);
            placed.centered(&second, Family::Text, size.w(0.5), song_center + gap);
        }
    }
    placed.inks
}

/// "#rank • pp" with a smaller "pp", or "#rank" alone without pp.
fn rank_line(placed: &mut Placed, card: &Card, size: Size) {
    let fonts = placed.fonts;
    let number_size = size.h(l::RANK_CAP_H) / fonts.cap_height(Family::Numbers);
    let line = |text: &str, size| Line {
        shaped: fonts.shape(text, Family::Numbers),
        size,
    };
    let rank = line(&format!("#{}", card.rank), number_size);
    let cap_center = size.h(l::RANK_Y_H);
    let center = size.w(l::STATS_X_W);
    if card.pp <= 0.0 {
        placed.centered(&rank, Family::Numbers, center, cap_center);
        return;
    }
    let pp = line(&format!("{:.2}", card.pp), number_size);
    let unit = line("pp", number_size * l::PP_SCALE);
    let (dot, dot_gap, unit_gap) = (
        size.h(l::DOT_DIAMETER_H),
        size.h(l::DOT_GAP_H),
        size.h(l::PP_GAP_H),
    );
    let total = rank.width() + dot_gap * 2.0 + dot + pp.width() + unit_gap + unit.width();
    let mut x = center - total / 2.0;
    placed.line(&rank, Family::Numbers, x, cap_center, Color::WHITE);
    x += rank.width() + dot_gap;
    if let Some(circle) = PathBuilder::from_circle(x + dot / 2.0, cap_center, dot / 2.0) {
        placed.inks.push(Ink {
            path: circle,
            color: white(l::DOT_ALPHA),
        });
    }
    x += dot + dot_gap;
    let baseline = cap_center + fonts.cap_height(Family::Numbers) * number_size / 2.0;
    placed.line_at_baseline(&pp, x, baseline, Color::WHITE);
    x += pp.width() + unit_gap;
    placed.line_at_baseline(&unit, x, baseline, white(l::PP_ALPHA));
}

struct Pill {
    label: Line,
    context: bool,
    width: f32,
}

fn draw_pills(canvas: &mut Pixmap, card: &Card, fonts: &FontSet, size: Size) {
    let text_size = size.h(l::PILL_CAP_H) / fonts.cap_height(Family::Text);
    let (pad, bars_width, bars_gap) = (
        size.h(l::PILL_PAD_H),
        size.h(l::BARS_WIDTH_H),
        size.h(l::BARS_GAP_H),
    );
    let pill = |text: &str, context: bool| {
        let label = label(fonts, text, text_size);
        let icon = if context { bars_width + bars_gap } else { 0.0 };
        Pill {
            width: label.width() + pad * 2.0 + icon,
            label,
            context,
        }
    };
    let pills: Vec<Pill> = card
        .badges
        .iter()
        .map(|badge| pill(badge, false))
        .chain(card.context.map(|context| pill(context, true)))
        .collect();
    if pills.is_empty() {
        return;
    }
    let gap = size.h(l::PILL_GAP_H);
    let total = pills.iter().map(|pill| pill.width).sum::<f32>() + gap * (pills.len() - 1) as f32;
    let (height, radius) = (size.h(l::PILL_HEIGHT_H), size.h(l::PILL_RADIUS_H));
    let center_y = size.h(l::PILLS_Y_H);
    let cap = size.h(l::PILL_CAP_H);
    let baseline = center_y + cap / 2.0;
    let mut x = size.w(l::STATS_X_W) - total / 2.0;
    let mut placed = Placed {
        fonts,
        inks: Vec::new(),
    };
    for pill in &pills {
        let fill_color = if pill.context {
            Color::from_rgba(0.0, 0.0, 0.0, l::CONTEXT_FILL_ALPHA)
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, l::BADGE_FILL_ALPHA)
        };
        let background = Rect::from_xywh(x, center_y - height / 2.0, pill.width, height)
            .and_then(|rect| shapes::rounded_rect(rect, Corners::all(radius)));
        if let (Some(path), Some(color)) = (background, fill_color) {
            fill(canvas, &path, color);
        }
        let mut text_left = x + pad;
        if pill.context {
            if let Some(bars) = shapes::bars(text_left, baseline, bars_width, cap) {
                fill(canvas, &bars, Color::WHITE);
            }
            text_left += bars_width + bars_gap;
        }
        placed.line_at_baseline(&pill.label, text_left, baseline, Color::WHITE);
        x += pill.width + gap;
    }
    for ink in placed.inks {
        fill_label(canvas, &ink.path, ink.color, text_size);
    }
}

struct Tab {
    left: f32,
    label: Line,
    show_star: bool,
}

impl Tab {
    fn new(card: &Card, fonts: &FontSet, size: Size) -> Tab {
        let text = match card.stars {
            Some(stars) => format!("{} {stars:.2}", card.difficulty.label),
            None => card.difficulty.label.clone(),
        };
        let label = label(fonts, &text, size.h(l::TAB_TEXT_H));
        let show_star = card.stars.is_some();
        let star = if show_star {
            size.h(l::TAB_GAP_H) + size.h(l::TAB_STAR_H)
        } else {
            0.0
        };
        let width = size.h(l::TAB_PAD_LEFT_H)
            + size.h(l::TAB_ICON_H)
            + size.h(l::TAB_GAP_H)
            + label.width()
            + star
            + size.h(l::TAB_PAD_RIGHT_H);
        Tab {
            left: size.width - width,
            label,
            show_star,
        }
    }

    fn draw(&self, canvas: &mut Pixmap, card: &Card, fonts: &FontSet, size: Size) {
        let color = tint(card.difficulty.color, l::TAB_TEXT_WHITENESS);
        let center_y = (size.h(l::TAB_HEIGHT_H) + size.w(l::FRAME_W) / 2.0) / 2.0;
        let icon = size.h(l::TAB_ICON_H);
        let mut x = self.left + size.h(l::TAB_PAD_LEFT_H);
        let stem = bsr_shell_play::preview::characteristic_icon(&card.characteristic)
            .unwrap_or("standard");
        if let Some(layer) = characteristic_icon(stem, icon, x, center_y - icon / 2.0, color) {
            let width = canvas.width() as usize;
            layer.draw(canvas.data_mut(), width, Blend::Over, |_, _| 1.0);
        }
        x += icon + size.h(l::TAB_GAP_H);
        let mut placed = Placed {
            fonts,
            inks: Vec::new(),
        };
        placed.line(&self.label, Family::Text, x, center_y, color);
        x += self.label.width() + size.h(l::TAB_GAP_H);
        for ink in placed.inks {
            fill_label(canvas, &ink.path, ink.color, self.label.size);
        }
        if self.show_star {
            let star = size.h(l::TAB_STAR_H);
            if let Some(path) = shapes::star(x, center_y - star / 2.0, star) {
                fill(canvas, &path, color);
            }
        }
    }
}

fn tint(color: Rgb, whiteness: f32) -> Color {
    let mix = |c: u8| (f32::from(c) + (255.0 - f32::from(c)) * whiteness) / 255.0;
    Color::from_rgba(mix(color.0), mix(color.1), mix(color.2), 1.0).unwrap_or(Color::WHITE)
}

/// The characteristic's icon in `color`, `size` square at (left, top).
fn characteristic_icon(stem: &str, size: f32, left: f32, top: f32, color: Color) -> Option<Layer> {
    let (_, alpha) = ICONS.iter().find(|(name, _)| *name == stem)?;
    let px = size.round().max(1.0) as usize;
    let icon = ICON_PX as f32;
    let region = Region {
        x: 0.0,
        y: 0.0,
        width: icon,
        height: icon,
    };
    let mask = raster::resample(alpha, ICON_PX as usize, 1, region, px, px);
    let color = color.premultiply().to_color_u8();
    let rgba = [color.red(), color.green(), color.blue(), color.alpha()];
    let data = mask
        .iter()
        .flat_map(|&alpha| rgba.map(|c| ((u16::from(c) * u16::from(alpha) + 127) / 255) as u8))
        .collect();
    Some(Layer {
        data,
        width: px,
        left: left.round() as i32,
        top: top.round() as i32,
    })
}

struct Avatar {
    center: (f32, f32),
    diameter: f32,
}

impl Avatar {
    fn new(size: Size) -> Avatar {
        Avatar {
            center: (size.w(l::AVATAR_X_W), size.h(l::AVATAR_Y_H)),
            diameter: size.h(l::AVATAR_DIAMETER_H),
        }
    }

    fn circle(&self) -> Option<Path> {
        PathBuilder::from_circle(self.center.0, self.center.1, self.diameter / 2.0)
    }

    /// The image centre-cropped to a `diameter` square around the avatar's centre.
    fn layer(&self, mut image: RgbaImage, diameter: f32) -> Layer {
        images::premultiply(&mut image);
        let px = diameter.round().max(1.0) as usize;
        let region = Region::cover(image.width(), image.height(), px as u32, px as u32);
        let data = raster::resample(&image, image.width() as usize, 4, region, px, px);
        let half = px as f32 / 2.0;
        Layer {
            data,
            width: px,
            left: (self.center.0 - half).round() as i32,
            top: (self.center.1 - half).round() as i32,
        }
    }

    fn draw(&self, canvas: &mut Pixmap, bytes: Option<&[u8]>) {
        let Some(image) = bytes.and_then(images::decode) else {
            if let Some(circle) = self.circle() {
                fill(canvas, &circle, Color::from_rgba8(60, 58, 70, 255));
            }
            return;
        };
        let layer = self.layer(image, self.diameter);
        let radius = self.diameter / 2.0;
        let center = (
            self.center.0 - layer.left as f32,
            self.center.1 - layer.top as f32,
        );
        let width = canvas.width() as usize;
        layer.draw(canvas.data_mut(), width, Blend::Over, |x, y| {
            let (dx, dy) = (x as f32 + 0.5 - center.0, y as f32 + 0.5 - center.1);
            (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0)
        });
    }

    /// BeatLeader's avatar effect: added onto the avatar at 1.5 times its size.
    fn draw_effect(&self, canvas: &mut Pixmap, bytes: &[u8], hue_degrees: f32, saturation: f32) {
        let Some(mut image) = images::decode(bytes) else {
            return;
        };
        images::shift_hue(&mut image, hue_degrees, saturation);
        let layer = self.layer(image, self.diameter * l::EFFECT_SCALE);
        let width = canvas.width() as usize;
        layer.draw(canvas.data_mut(), width, Blend::Plus, |_, _| 1.0);
    }
}
