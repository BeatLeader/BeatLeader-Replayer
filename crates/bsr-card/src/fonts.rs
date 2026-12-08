use harfrust::{ShaperData, UnicodeBuffer};
use skrifa::charmap::Charmap;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlineGlyphCollection, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use tiny_skia::PathBuilder;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Text,
    Numbers,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Role {
    Text,
    Numbers,
    Fallback,
}

pub struct FontFile {
    pub name: &'static str,
    role: Role,
}

/// Served from web/assets/fonts/card/ (OFL); the fallback is loaded only for text that needs it.
pub const FONT_FILES: [FontFile; 3] = [
    FontFile {
        name: "NotoSans-Bold.ttf",
        role: Role::Text,
    },
    FontFile {
        name: "Teko-SemiBold.ttf",
        role: Role::Numbers,
    },
    FontFile {
        name: "NotoSansCJKjp-Bold.otf",
        role: Role::Fallback,
    },
];

#[derive(Debug)]
pub enum FontError {
    UnknownFile(String),
    Unreadable(String),
}

impl std::fmt::Display for FontError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FontError::UnknownFile(name) => write!(f, "{name} is not a card font"),
            FontError::Unreadable(name) => write!(f, "{name} is not a readable font"),
        }
    }
}

impl std::error::Error for FontError {}

struct Font {
    file: &'static str,
    role: Role,
    font: FontRef<'static>,
    charmap: Charmap<'static>,
    outlines: OutlineGlyphCollection<'static>,
    shaper_data: ShaperData,
    units_per_em: f32,
    cap_height: f32,
}

impl Font {
    fn covers(&self, ch: char) -> bool {
        self.charmap
            .map(ch)
            .is_some_and(|glyph| glyph != GlyphId::NOTDEF)
    }
}

#[derive(Default)]
pub struct FontSet {
    fonts: Vec<Font>,
}

impl FontSet {
    pub fn add(&mut self, name: &str, data: &'static [u8]) -> Result<(), FontError> {
        let file = FONT_FILES
            .iter()
            .find(|file| file.name == name)
            .ok_or_else(|| FontError::UnknownFile(name.to_owned()))?;
        let font = FontRef::new(data).map_err(|_| FontError::Unreadable(name.to_owned()))?;
        let metrics = font.metrics(Size::unscaled(), LocationRef::default());
        let units_per_em = f32::from(metrics.units_per_em.max(1));
        let entry = Font {
            file: file.name,
            role: file.role,
            charmap: font.charmap(),
            outlines: font.outline_glyphs(),
            shaper_data: ShaperData::new(&font),
            units_per_em,
            cap_height: metrics.cap_height.unwrap_or(0.7 * units_per_em) / units_per_em,
            font,
        };
        self.fonts.retain(|loaded| loaded.file != file.name);
        self.fonts.push(entry);
        self.fonts.sort_by_key(|font| font.role);
        Ok(())
    }

    pub fn contains(&self, name: &str) -> bool {
        self.fonts.iter().any(|font| font.file == name)
    }

    /// The font files to add before drawing these texts.
    pub fn missing<'t>(&self, texts: impl IntoIterator<Item = &'t str>) -> Vec<&'static str> {
        let needs_fallback = texts.into_iter().flat_map(str::chars).any(is_cjk);
        FONT_FILES
            .iter()
            .filter(|file| file.role != Role::Fallback || needs_fallback)
            .map(|file| file.name)
            .filter(|name| !self.fonts.iter().any(|font| font.file == *name))
            .collect()
    }

    /// Indices into `fonts` in fallback order: Teko for numbers, then Noto Sans, then CJK.
    fn chain(&self, family: Family) -> Vec<usize> {
        let order = |role: Role| match (family, role) {
            (Family::Numbers, Role::Numbers) => Some(0),
            (_, Role::Text) => Some(1),
            (_, Role::Fallback) => Some(2),
            (Family::Text, Role::Numbers) => None,
        };
        let mut chain: Vec<usize> = (0..self.fonts.len())
            .filter(|&i| order(self.fonts[i].role).is_some())
            .collect();
        chain.sort_by_key(|&i| order(self.fonts[i].role));
        chain
    }

    pub fn cap_height(&self, family: Family) -> f32 {
        self.chain(family)
            .first()
            .map_or(0.7, |&i| self.fonts[i].cap_height)
    }

    /// Glyphs at 1 px; characters no font covers are left out.
    pub fn shape(&self, text: &str, family: Family) -> Shaped {
        let chain = self.chain(family);
        let mut shaped = Shaped::default();
        let mut run = String::new();
        let mut run_font: Option<usize> = None;
        for ch in text.chars() {
            let covering = chain.iter().copied().find(|&i| self.fonts[i].covers(ch));
            let font = match (covering, run_font) {
                (_, Some(current)) if continues_run(ch) => current,
                (Some(found), _) => found,
                (None, Some(current)) if ch.is_whitespace() => current,
                _ => continue,
            };
            if run_font.is_some_and(|current| current != font) {
                shaped.push_run(self, run_font.unwrap(), &run);
                run.clear();
            }
            run_font = Some(font);
            run.push(ch);
        }
        if let Some(font) = run_font {
            shaped.push_run(self, font, &run);
        }
        shaped
    }
}

fn continues_run(ch: char) -> bool {
    matches!(ch, ' ' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{0300}'..='\u{036f}')
}

/// Kana, Hangul, CJK ideographs and their punctuation: the fallback font's ranges.
pub(crate) fn is_cjk(ch: char) -> bool {
    matches!(ch,
        '\u{1100}'..='\u{11ff}'
        | '\u{2e80}'..='\u{2fdf}'
        | '\u{3000}'..='\u{33ff}'
        | '\u{3400}'..='\u{4dbf}'
        | '\u{4e00}'..='\u{9fff}'
        | '\u{a960}'..='\u{a97f}'
        | '\u{ac00}'..='\u{d7ff}'
        | '\u{f900}'..='\u{faff}'
        | '\u{fe30}'..='\u{fe4f}'
        | '\u{ff00}'..='\u{ffef}'
        | '\u{20000}'..='\u{3134f}')
}

#[derive(Default)]
pub struct Shaped {
    glyphs: Vec<PlacedGlyph>,
    /// In ems.
    pub width: f32,
}

struct PlacedGlyph {
    font: usize,
    id: GlyphId,
    x: f32,
    y: f32,
}

impl Shaped {
    fn push_run(&mut self, fonts: &FontSet, font_index: usize, text: &str) {
        let font = &fonts.fonts[font_index];
        let mut buffer = UnicodeBuffer::new();
        buffer.push_str(text);
        buffer.guess_segment_properties();
        let shaper = font.shaper_data.shaper(&font.font).build();
        let output = shaper.shape(buffer, harfrust::ShapeOptions::new());
        let scale = 1.0 / font.units_per_em;
        for (info, position) in output.glyph_infos().iter().zip(output.glyph_positions()) {
            self.glyphs.push(PlacedGlyph {
                font: font_index,
                id: GlyphId::new(info.glyph_id),
                x: self.width + position.x_offset as f32 * scale,
                y: position.y_offset as f32 * scale,
            });
            self.width += position.x_advance as f32 * scale;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.glyphs.is_empty()
    }

    /// The glyphs spread `em` further apart.
    pub fn tracked(mut self, em: f32) -> Shaped {
        for (i, glyph) in self.glyphs.iter_mut().enumerate() {
            glyph.x += i as f32 * em;
        }
        self.width += self.glyphs.len().saturating_sub(1) as f32 * em;
        self
    }

    /// Appends the outlines at `size` px with the pen at (`x`, `baseline`).
    pub fn append_to(
        &self,
        fonts: &FontSet,
        path: &mut PathBuilder,
        x: f32,
        baseline: f32,
        size: f32,
    ) {
        for glyph in &self.glyphs {
            let Some(outline) = fonts.fonts[glyph.font].outlines.get(glyph.id) else {
                continue;
            };
            let mut pen = PathPen {
                path,
                x: x + glyph.x * size,
                y: baseline - glyph.y * size,
            };
            let settings = DrawSettings::unhinted(Size::new(size), LocationRef::default());
            let _ = outline.draw(settings, &mut pen);
        }
    }
}

struct PathPen<'a> {
    path: &'a mut PathBuilder,
    x: f32,
    y: f32,
}

impl OutlinePen for PathPen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.path.move_to(self.x + x, self.y - y);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        self.path.line_to(self.x + x, self.y - y);
    }

    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.path
            .quad_to(self.x + cx0, self.y - cy0, self.x + x, self.y - y);
    }

    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.path.cubic_to(
            self.x + cx0,
            self.y - cy0,
            self.x + cx1,
            self.y - cy1,
            self.x + x,
            self.y - y,
        );
    }

    fn close(&mut self) {
        self.path.close();
    }
}
