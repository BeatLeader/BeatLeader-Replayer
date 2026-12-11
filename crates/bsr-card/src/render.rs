use tiny_skia::Pixmap;

use crate::background;
use crate::fonts::{Family, FontSet};
use crate::home::HomeCard;
use crate::images;
use crate::layout::{self as l, Colors, View};
use crate::live::LiveCard;
use crate::map::MapCard;
use crate::overlay::Overlay;
use crate::paint::{self, circle_coverage, Tab};
use crate::playlist::PlaylistCard;
use crate::raster::to_byte;
use crate::score::Card;
use crate::shapes;

pub const MIN_WIDTH: u32 = 256;
pub const MAX_WIDTH: u32 = 2400;

/// A link preview card: a score's replay, a map, a playlist, a live stream or the player itself.
pub enum Preview {
    Replay(Card),
    Map(MapCard),
    Playlist(PlaylistCard),
    Live(LiveCard),
    Home(HomeCard),
}

#[derive(Debug)]
pub enum PreviewError {
    UnknownKind(String),
    Json(serde_json::Error),
}

impl std::fmt::Display for PreviewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PreviewError::UnknownKind(kind) => write!(f, "{kind} is not a kind of card"),
            PreviewError::Json(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for PreviewError {}

impl Preview {
    /// `replay`: `api.beatleader.com/score/<id>`'s answer; the others: their card's fields (map.rs, playlist.rs,
    /// live.rs, home.rs).
    pub fn from_json(kind: &str, json: &str) -> Result<Preview, PreviewError> {
        let parsed = match kind {
            "replay" => Card::from_score_json(json).map(Preview::Replay),
            "map" => serde_json::from_str(json).map(Preview::Map),
            "playlist" => serde_json::from_str(json).map(Preview::Playlist),
            "live" => serde_json::from_str(json).map(Preview::Live),
            "home" => serde_json::from_str(json).map(Preview::Home),
            other => return Err(PreviewError::UnknownKind(other.to_owned())),
        };
        parsed.map_err(PreviewError::Json)
    }

    /// The pictures to fetch, each once, in the order `Images::new` takes their bytes.
    pub fn image_urls(&self) -> Vec<String> {
        let urls = match self {
            Preview::Replay(card) => card.image_urls(),
            Preview::Map(card) => card.image_urls(),
            Preview::Playlist(card) => card.image_urls(),
            Preview::Live(card) => card.image_urls(),
            Preview::Home(card) => card.image_urls(),
        };
        let mut unique: Vec<String> = Vec::new();
        for url in urls {
            if !url.is_empty() && !unique.iter().any(|known| known == url) {
                unique.push(url.to_owned());
            }
        }
        unique
    }

    /// Every text the card draws with its family, for `FontSet::missing`.
    pub fn texts(&self) -> Vec<(String, Family)> {
        match self {
            Preview::Replay(card) => card.texts(),
            Preview::Map(card) => card.texts(),
            Preview::Playlist(card) => card.texts(),
            Preview::Live(card) => card.texts(),
            Preview::Home(card) => card.texts(),
        }
    }

    /// The font files to add before drawing (ask again after adding them, see `FontSet::missing`).
    pub fn missing_fonts(&self, fonts: &FontSet) -> Vec<&'static str> {
        let texts = self.texts();
        fonts.missing(texts.iter().map(|(text, family)| (text.as_str(), *family)))
    }
}

/// The pictures' bytes by URL; a missing one is drawn without.
pub struct Images<'a> {
    entries: Vec<(String, &'a [u8])>,
}

impl<'a> Images<'a> {
    /// `bytes` in the order of `Preview::image_urls`, `None` for those that couldn't be fetched.
    pub fn new(urls: Vec<String>, bytes: Vec<Option<&'a [u8]>>) -> Images<'a> {
        Images {
            entries: urls
                .into_iter()
                .zip(bytes)
                .filter_map(|(url, bytes)| Some((url, bytes?)))
                .collect(),
        }
    }

    pub fn get(&self, url: Option<&str>) -> Option<&'a [u8]> {
        let url = url?;
        self.entries
            .iter()
            .find(|(known, _)| known == url)
            .map(|(_, bytes)| *bytes)
    }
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
    preview: &Preview,
    images: &Images,
    fonts: &FontSet,
    width: u32,
) -> Result<Vec<u8>, RenderError> {
    let pixmap = draw(preview, images, fonts, width).ok_or(RenderError::Canvas)?;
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

/// Layered as the page stacks them: the body (panel, carve, frame), the tab, the card's content, all inside the
/// card's rounded corners.
pub fn draw(preview: &Preview, images: &Images, fonts: &FontSet, width: u32) -> Option<Pixmap> {
    let view = View::new(width.clamp(MIN_WIDTH, MAX_WIDTH));
    let mut canvas = Pixmap::new(view.width, view.height)?;
    match preview {
        Preview::Replay(card) => card.draw(&mut canvas, &view, fonts, images),
        Preview::Map(card) => card.draw(&mut canvas, &view, fonts, images),
        Preview::Playlist(card) => card.draw(&mut canvas, &view, fonts, images),
        Preview::Live(card) => card.draw(&mut canvas, &view, fonts, images),
        Preview::Home(card) => card.draw(&mut canvas, &view, fonts, images),
    }
    clip_corners(&mut canvas, &view);
    Some(canvas)
}

/// The kit's shell: the background (`cover`, else the card's dark colour) in its panel and frame with the overlay in the
/// saber colours, then the tab notched into the panel.
pub(crate) fn draw_body(
    canvas: &mut Pixmap,
    view: &View,
    fonts: &FontSet,
    cover: Option<&[u8]>,
    colors: &Colors,
    tab: &Tab,
    overlay: Option<Overlay>,
) {
    let Some(panel) = shapes::panel(view.css_height(), tab.notch_width(), tab.height)
        .and_then(|path| paint::fill_mask(view, &path))
    else {
        return;
    };
    let cover = cover.and_then(images::decode);
    background::draw(
        canvas,
        view,
        cover.as_ref(),
        colors,
        &panel,
        overlay.as_ref(),
    );
    tab.draw(canvas, view, fonts);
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
