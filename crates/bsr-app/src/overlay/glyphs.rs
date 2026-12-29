//! The characters Teko-Medium SDF lacks, outlined by the system's fonts: on Windows the ones BSML makes the font's
//! fallbacks, in its order; elsewhere the UI's. Each file is read when a character first needs it.

use std::sync::{Arc, LazyLock, Mutex};

use bsr_shell_hud::tmp_text::{FaceLines, GlyphRaster, GlyphSource};
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};

/// BSML's SetUpFontFallbacksAsync families: (file, face in a collection).
#[cfg(windows)]
const BSML_FONTS: [(&str, u32); 17] = [
    ("segoeui.ttf", 0),
    ("seguiemj.ttf", 0),
    ("seguisym.ttf", 0),
    ("seguihis.ttf", 0),
    ("micross.ttf", 0),
    ("himalaya.ttf", 0),
    ("msjh.ttc", 1),
    ("ntailu.ttf", 0),
    ("phagspa.ttf", 0),
    ("taile.ttf", 0),
    ("msyh.ttc", 1),
    ("msyi.ttf", 0),
    ("gadugi.ttf", 0),
    ("Nirmala.ttf", 0),
    ("Nirmala.ttc", 0),
    ("malgun.ttf", 0),
    ("simsun.ttc", 0),
];

enum Entry {
    #[cfg(windows)]
    Unread(std::path::PathBuf, u32),
    Read(egui::FontData),
    Unreadable,
}

impl Entry {
    #[cfg(windows)]
    fn read(&mut self) {
        if let Entry::Unread(path, index) = self {
            *self = match std::fs::read(&*path) {
                Ok(bytes) => {
                    let mut data = egui::FontData::from_owned(bytes);
                    data.index = *index;
                    Entry::Read(data)
                }
                Err(_) => Entry::Unreadable,
            };
        }
    }

    #[cfg(not(windows))]
    fn read(&mut self) {}

    fn font(&mut self) -> Option<FontRef<'_>> {
        self.read();
        match self {
            Entry::Read(data) => FontRef::from_index(data.bytes(), data.index).ok(),
            _ => None,
        }
    }
}

#[derive(Default)]
struct Fonts(Option<Vec<Entry>>);

impl Fonts {
    fn entries(&mut self) -> &mut Vec<Entry> {
        self.0.get_or_insert_with(entries)
    }
}

#[cfg(windows)]
fn entries() -> Vec<Entry> {
    let dir = std::env::var_os("WINDIR")
        .map_or_else(|| std::path::PathBuf::from(r"C:\Windows"), Into::into)
        .join("Fonts");
    BSML_FONTS
        .iter()
        .map(|&(file, index)| Entry::Unread(dir.join(file), index))
        .collect()
}

#[cfg(not(windows))]
fn entries() -> Vec<Entry> {
    let regular = crate::platform::system_fonts()
        .ok()
        .map(|[regular, ..]| regular);
    regular
        .into_iter()
        .chain(
            crate::platform::fallback_fonts()
                .into_iter()
                .map(|(_, data)| data),
        )
        .map(|data| match FontRef::from_index(data.bytes(), data.index) {
            Ok(_) => Entry::Read(data),
            Err(_) => Entry::Unreadable,
        })
        .collect()
}

/// One set of fonts for the overlay and the Hit scores editor.
#[derive(Clone)]
pub(crate) struct SystemGlyphs(Arc<Mutex<Fonts>>);

static SHARED: LazyLock<SystemGlyphs> =
    LazyLock::new(|| SystemGlyphs(Arc::new(Mutex::new(Fonts::default()))));

impl SystemGlyphs {
    pub(crate) fn shared() -> Box<dyn GlyphSource> {
        Box::new(SHARED.clone())
    }
}

impl GlyphSource for SystemGlyphs {
    fn lines(&mut self, em: f64) -> Option<FaceLines> {
        let mut fonts = self.0.lock().ok()?;
        let font = fonts.entries().iter_mut().find_map(Entry::font)?;
        let metrics = font.metrics(Size::new(em as f32), LocationRef::default());
        let (ascent, descent) = (f64::from(metrics.ascent), f64::from(metrics.descent));
        Some(FaceLines {
            ascent,
            descent,
            cap: metrics.cap_height.map_or(ascent * 0.7, f64::from),
            mean: metrics.x_height.map_or(ascent * 0.5, f64::from),
            line_height: ascent - descent + f64::from(metrics.leading),
        })
    }

    fn glyph(&mut self, code: u32, em: f64) -> Option<GlyphRaster> {
        let mut fonts = self.0.lock().ok()?;
        for entry in fonts.entries().iter_mut() {
            let Some(font) = entry.font() else {
                continue;
            };
            let Some(id) = font.charmap().map(code).filter(|&id| id != GlyphId::NOTDEF) else {
                continue;
            };
            let size = Size::new(em as f32);
            let location = LocationRef::default();
            let advance = font
                .glyph_metrics(size, location)
                .advance_width(id)
                .map_or(0.0, f64::from);
            let mut pen = Flattened::default();
            if let Some(outline) = font.outline_glyphs().get(id) {
                let _ = outline.draw(DrawSettings::unhinted(size, location), &mut pen);
            }
            return Some(pen.raster(advance));
        }
        None
    }
}

/// An outline as polygons, y up.
#[derive(Default)]
struct Flattened {
    edges: Vec<[f64; 4]>,
    start: [f64; 2],
    at: [f64; 2],
}

/// Pixels a curve may stray from its segments.
const TOLERANCE: f64 = 0.2;

impl Flattened {
    fn line(&mut self, to: [f64; 2]) {
        if self.at != to {
            self.edges.push([self.at[0], self.at[1], to[0], to[1]]);
        }
        self.at = to;
    }

    fn segments(deviation: f64, scale: f64) -> usize {
        ((deviation * scale / TOLERANCE).sqrt().ceil() as usize).clamp(1, 100)
    }

    /// Pixel centres inside by the non-zero rule.
    fn raster(&self, advance: f64) -> GlyphRaster {
        let empty = GlyphRaster {
            coverage: Vec::new(),
            width: 0,
            height: 0,
            left: 0,
            top: 0,
            advance,
        };
        if self.edges.is_empty() {
            return empty;
        }
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for e in &self.edges {
            x0 = x0.min(e[0]).min(e[2]);
            x1 = x1.max(e[0]).max(e[2]);
            y0 = y0.min(e[1]).min(e[3]);
            y1 = y1.max(e[1]).max(e[3]);
        }
        let (left, top) = (x0.floor(), y1.ceil());
        let width = (x1.ceil() - left) as usize;
        let height = (top - y0.floor()) as usize;
        if width == 0 || height == 0 {
            return empty;
        }
        let mut coverage = vec![0u8; width * height];
        let mut crossings: Vec<(f64, i32)> = Vec::new();
        for row in 0..height {
            let y = top - row as f64 - 0.5;
            crossings.clear();
            for &[ax, ay, bx, by] in &self.edges {
                if (ay <= y) != (by <= y) {
                    let x = ax + (y - ay) * (bx - ax) / (by - ay);
                    crossings.push((x, if by > ay { 1 } else { -1 }));
                }
            }
            crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut winding = 0;
            for pair in crossings.windows(2) {
                winding += pair[0].1;
                if winding == 0 {
                    continue;
                }
                let first = (pair[0].0 - left - 0.5).ceil().max(0.0) as usize;
                let end = ((pair[1].0 - left - 0.5).ceil().max(0.0) as usize).min(width);
                if first < end {
                    coverage[row * width + first..row * width + end].fill(255);
                }
            }
        }
        GlyphRaster {
            coverage,
            width,
            height,
            left: left as i32,
            top: top as i32,
            advance,
        }
    }
}

impl OutlinePen for Flattened {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        self.start = [f64::from(x), f64::from(y)];
        self.at = self.start;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.line([f64::from(x), f64::from(y)]);
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let (p0, p1, p2) = (
            self.at,
            [f64::from(cx0), f64::from(cy0)],
            [f64::from(x), f64::from(y)],
        );
        let deviation = (p0[0] - 2.0 * p1[0] + p2[0]).hypot(p0[1] - 2.0 * p1[1] + p2[1]);
        let n = Self::segments(deviation, 0.125);
        for k in 1..=n {
            let t = k as f64 / n as f64;
            let u = 1.0 - t;
            let point = |i: usize| u * u * p0[i] + 2.0 * u * t * p1[i] + t * t * p2[i];
            self.line([point(0), point(1)]);
        }
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let p0 = self.at;
        let [p1, p2, p3] =
            [[cx0, cy0], [cx1, cy1], [x, y]].map(|[x, y]| [f64::from(x), f64::from(y)]);
        let second = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
            (a[0] - 2.0 * b[0] + c[0]).hypot(a[1] - 2.0 * b[1] + c[1])
        };
        let deviation = second(p0, p1, p2).max(second(p1, p2, p3));
        let n = Self::segments(deviation, 0.75);
        for k in 1..=n {
            let t = k as f64 / n as f64;
            let u = 1.0 - t;
            let point = |i: usize| {
                u * u * u * p0[i]
                    + 3.0 * u * u * t * p1[i]
                    + 3.0 * u * t * t * p2[i]
                    + t * t * t * p3[i]
            };
            self.line([point(0), point(1)]);
        }
    }

    fn close(&mut self) {
        let start = self.start;
        self.line(start);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_fills_the_pixels_whose_centres_it_covers() {
        let mut pen = Flattened::default();
        pen.move_to(1.0, 0.0);
        pen.line_to(5.0, 0.0);
        pen.line_to(5.0, 4.0);
        pen.line_to(1.0, 4.0);
        pen.close();
        let raster = pen.raster(6.0);
        assert_eq!(
            (raster.left, raster.top, raster.width, raster.height),
            (1, 4, 4, 4)
        );
        assert!(raster.coverage.iter().all(|&v| v == 255));
    }

    #[test]
    fn a_counter_wound_the_other_way_stays_empty() {
        let mut pen = Flattened::default();
        for (outer, [a, b]) in [(true, [0.0, 6.0]), (false, [2.0, 4.0])] {
            pen.move_to(a, a);
            let corners = [[b, a], [b, b], [a, b]];
            let corners = if outer {
                corners
            } else {
                [corners[2], corners[1], corners[0]]
            };
            for [x, y] in corners {
                pen.line_to(x, y);
            }
            pen.close();
        }
        let raster = pen.raster(6.0);
        assert_eq!((raster.width, raster.height), (6, 6));
        let inside: Vec<bool> = raster.coverage.iter().map(|&v| v > 0).collect();
        assert!(inside[0] && inside[5 * 6 + 5]);
        assert!(!inside[2 * 6 + 2] && !inside[3 * 6 + 3]);
    }

    #[cfg(windows)]
    #[test]
    fn the_reported_characters_come_from_bsmls_fonts() {
        let mut fonts = SystemGlyphs(Arc::new(Mutex::new(Fonts::default())));
        if fonts.lines(64.0).is_none() {
            return;
        }
        for code in [0x2022, 0x2A4A, 0x1F600] {
            let glyph = fonts.glyph(code, 256.0).unwrap();
            assert!(glyph.coverage.iter().any(|&v| v > 0), "{code:x}");
            assert!(glyph.advance > 0.0);
        }
        assert!(fonts.glyph(0x10FFFD, 256.0).is_none());
    }
}
