use harfrust::{ShaperData, UnicodeBuffer};
use skrifa::charmap::Charmap;
use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlineGlyphCollection, OutlinePen};
use skrifa::{FontRef, GlyphId, MetadataProvider};
use tiny_skia::PathBuilder;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// Names, titles and chips: Noto Sans 800.
    Text,
    /// The tab and the LIVE pill: Noto Sans 900.
    Tab,
    /// Numbers: Teko 600.
    Numbers,
    /// Quieter lines (the mapper, subtitles, the tagline): Noto Sans 700.
    Bold,
    /// A playlist row's subtitle: Noto Sans 600.
    SemiBold,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Role {
    Text,
    Tab,
    Numbers,
    Bold,
    SemiBold,
    Japanese,
    JapaneseBold,
    Symbols,
    Emoji,
    Fallback,
}

impl Role {
    fn primary(family: Family) -> Role {
        match family {
            Family::Text => Role::Text,
            Family::Tab => Role::Tab,
            Family::Numbers => Role::Numbers,
            Family::Bold => Role::Bold,
            Family::SemiBold => Role::SemiBold,
        }
    }

    /// Noto Sans JP comes in 700 and 800 (as the design loads it): CSS takes 800 for 800 and 900, 700 for 600 and 700.
    fn japanese(family: Family) -> Role {
        match family {
            Family::Text | Family::Tab => Role::Japanese,
            Family::Numbers | Family::Bold | Family::SemiBold => Role::JapaneseBold,
        }
    }
}

pub struct FontFile {
    pub name: &'static str,
    role: Role,
}

/// Served from web/assets/fonts/card/ (OFL): Google Fonts' variable fonts at the design's weights, Noto Sans Symbols 2
/// for symbols Noto Sans JP lacks, Noto Emoji (monochrome) and Noto Sans CJK for JP's other gaps (Hangul, simplified
/// Chinese), standing in for Chrome's system fallback. Each is loaded only for text that needs it.
pub const FONT_FILES: [FontFile; 10] = [
    FontFile {
        name: "NotoSans-ExtraBold.ttf",
        role: Role::Text,
    },
    FontFile {
        name: "NotoSans-Black.ttf",
        role: Role::Tab,
    },
    FontFile {
        name: "Teko-SemiBold.ttf",
        role: Role::Numbers,
    },
    FontFile {
        name: "NotoSans-Bold.ttf",
        role: Role::Bold,
    },
    FontFile {
        name: "NotoSans-SemiBold.ttf",
        role: Role::SemiBold,
    },
    FontFile {
        name: "NotoSansJP-ExtraBold.ttf",
        role: Role::Japanese,
    },
    FontFile {
        name: "NotoSansJP-Bold.ttf",
        role: Role::JapaneseBold,
    },
    FontFile {
        name: "NotoSansSymbols2-Regular.ttf",
        role: Role::Symbols,
    },
    FontFile {
        name: "NotoEmoji-Bold.ttf",
        role: Role::Emoji,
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
    /// In ems.
    ascent: f32,
    descent: f32,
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
            ascent: metrics.ascent / units_per_em,
            descent: -metrics.descent / units_per_em,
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

    fn loaded(&self, role: Role) -> Option<&Font> {
        self.fonts.iter().find(|font| font.role == role)
    }

    /// The font files to add before drawing these texts in their families. Ask again after adding them until none is
    /// missing: which fallback a character needs shows only once the fonts before it are in.
    pub fn missing<'t>(
        &self,
        texts: impl IntoIterator<Item = (&'t str, Family)>,
    ) -> Vec<&'static str> {
        let mut needed: Vec<Role> = Vec::new();
        for (text, family) in texts {
            let primary = Role::primary(family);
            needed.push(primary);
            for ch in text
                .chars()
                .filter(|&ch| !ch.is_whitespace() && !continues_run(ch))
            {
                if let Some(role) = self.next_fallback(family, ch) {
                    needed.push(role);
                }
            }
        }
        FONT_FILES
            .iter()
            .filter(|file| needed.contains(&file.role))
            .map(|file| file.name)
            .filter(|name| !self.contains(name))
            .collect()
    }

    /// The first font of the character's fallback chain not loaded yet, unless a loaded one before it has it. CJK and
    /// emoji skip the fonts known to lack them; other characters go no further than the family's font.
    fn next_fallback(&self, family: Family, ch: char) -> Option<Role> {
        let (cjk, emoji) = (is_cjk(ch), is_emoji(ch));
        if !cjk && !is_symbol(ch) {
            return None;
        }
        let mut chain = vec![Role::primary(family)];
        if !emoji && !is_hangul(ch) {
            chain.push(Role::japanese(family));
        }
        if !cjk {
            if !emoji {
                chain.push(Role::Symbols);
            }
            chain.push(Role::Emoji);
        } else {
            chain.push(Role::Fallback);
        }
        for role in chain {
            // the family's own font: known to lack CJK and emoji, so their fallback is asked for at once
            if role == Role::primary(family) && (cjk || emoji) {
                continue;
            }
            match self.loaded(role) {
                None => return Some(role),
                Some(font) if font.covers(ch) => return None,
                Some(_) => {}
            }
        }
        None
    }

    /// Indices into `fonts` in CSS fallback order: the family's font, Noto Sans JP, then the system fallback's stand-ins.
    fn chain(&self, family: Family) -> Vec<usize> {
        let (primary, japanese) = (Role::primary(family), Role::japanese(family));
        let order = |role: Role| match role {
            role if role == primary => Some(0),
            role if role == japanese => Some(1),
            Role::Symbols => Some(2),
            Role::Emoji => Some(3),
            Role::Fallback => Some(4),
            _ => None,
        };
        let mut chain: Vec<usize> = (0..self.fonts.len())
            .filter(|&i| order(self.fonts[i].role).is_some())
            .collect();
        chain.sort_by_key(|&i| order(self.fonts[i].role));
        chain
    }

    /// The first font of the chain with the character, but emoji come from the emoji font before the symbol font, as
    /// Chrome takes them.
    fn font_for(&self, chain: &[usize], ch: char) -> Option<usize> {
        let mut covering = chain.iter().copied().filter(|&i| self.fonts[i].covers(ch));
        let first = covering.next()?;
        if is_emoji(ch) && self.fonts[first].role == Role::Symbols {
            if let Some(emoji) = covering.find(|&i| self.fonts[i].role == Role::Emoji) {
                return Some(emoji);
            }
        }
        Some(first)
    }

    /// The baseline in a line box `line_height` tall of text at `size`, both CSS px: Blink's, from the family's own
    /// font with its ascent and descent rounded to whole px.
    pub fn baseline(&self, family: Family, size: f32, line_height: f32) -> f32 {
        let (ascent, descent) = self.chain(family).first().map_or((1.069, 0.293), |&i| {
            (self.fonts[i].ascent, self.fonts[i].descent)
        });
        let (ascent, descent) = ((ascent * size).round(), (descent * size).round());
        ((line_height - (ascent + descent)) / 2.0).floor() + ascent
    }

    /// Glyphs at 1 px; characters no font covers are left out.
    pub fn shape(&self, text: &str, family: Family) -> Shaped {
        let chain = self.chain(family);
        let mut shaped = Shaped::default();
        let mut run = String::new();
        let mut run_font: Option<usize> = None;
        for ch in text.chars() {
            let covering = self.font_for(&chain, ch);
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

/// Joiners, variation selectors and combining marks stay with their base; spaces come from the first font with them, as
/// Chrome shapes with the primary font before the fallbacks.
fn continues_run(ch: char) -> bool {
    matches!(ch, '\u{200d}' | '\u{fe00}'..='\u{fe0f}' | '\u{0300}'..='\u{036f}')
}

/// Kana, Hangul, CJK ideographs and their punctuation: the CJK fonts' ranges.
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

/// Punctuation, arrows, dingbats and the other symbol blocks, and the supplementary ones (mahjong to legacy computing).
fn is_symbol(ch: char) -> bool {
    matches!(ch, '\u{2000}'..='\u{2bff}' | '\u{1f000}'..='\u{1fbff}')
}

/// Pictographs, emoticons and flags: emoji shown as emoji by default.
fn is_emoji(ch: char) -> bool {
    matches!(ch,
        '\u{1f1e6}'..='\u{1f1ff}' | '\u{1f300}'..='\u{1f64f}' | '\u{1f680}'..='\u{1f6ff}' | '\u{1f900}'..='\u{1faff}')
}

/// Noto Sans JP has none.
fn is_hangul(ch: char) -> bool {
    matches!(ch,
        '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{a960}'..='\u{a97f}' | '\u{ac00}'..='\u{d7ff}')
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

    /// CSS `letter-spacing`: `em` after every glyph, the last one included (as Chrome does).
    pub fn spaced(mut self, em: f32) -> Shaped {
        for (i, glyph) in self.glyphs.iter_mut().enumerate() {
            glyph.x += i as f32 * em;
        }
        self.width += self.glyphs.len() as f32 * em;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hangul_needs_the_cjk_fallback_at_once() {
        let fonts = FontSet::default();
        let missing = fonts.missing([("한국어", Family::Text)]);
        assert!(missing.contains(&"NotoSansCJKjp-Bold.otf"));
        assert!(!missing.contains(&"NotoSansJP-ExtraBold.ttf"));
        let missing = fonts.missing([("レッド", Family::Text)]);
        assert!(missing.contains(&"NotoSansJP-ExtraBold.ttf"));
        assert!(!missing.contains(&"NotoSansCJKjp-Bold.otf"));
        assert_eq!(
            fonts.missing([("Douxon", Family::Text)]),
            ["NotoSans-ExtraBold.ttf"]
        );
        // the lighter weights fall back to Noto Sans JP 700
        assert_eq!(
            fonts.missing([("毎日", Family::Bold)]),
            ["NotoSans-Bold.ttf", "NotoSansJP-Bold.ttf"]
        );
    }

    fn add(fonts: &mut FontSet, name: &str) {
        let path = format!(
            "{}/../../web/assets/fonts/card/{name}",
            env!("CARGO_MANIFEST_DIR")
        );
        let data = std::fs::read(path).unwrap().leak();
        fonts.add(name, data).unwrap();
    }

    #[test]
    fn symbols_ask_for_noto_sans_jp_then_symbols_2() {
        let mut fonts = FontSet::default();
        for name in [
            "NotoSans-ExtraBold.ttf",
            "NotoSans-Black.ttf",
            "Teko-SemiBold.ttf",
        ] {
            add(&mut fonts, name);
        }
        assert!(fonts.missing([("lotus", Family::Text)]).is_empty());
        assert_eq!(
            fonts.missing([("lotus ❀", Family::Text)]),
            ["NotoSansJP-ExtraBold.ttf"]
        );
        add(&mut fonts, "NotoSansJP-ExtraBold.ttf");
        assert!(fonts.missing([("lotus ❀", Family::Text)]).is_empty());
        assert_eq!(
            fonts.missing([("❤", Family::Text)]),
            ["NotoSansSymbols2-Regular.ttf"]
        );
        add(&mut fonts, "NotoSansSymbols2-Regular.ttf");
        assert!(fonts.missing([("❤", Family::Text)]).is_empty());
        assert!(!fonts.shape("lotus ❀ ❤", Family::Text).is_empty());
    }

    #[test]
    fn emoji_come_from_noto_emoji_even_when_symbols_2_has_them() {
        let mut fonts = FontSet::default();
        for name in [
            "NotoSans-ExtraBold.ttf",
            "NotoSans-Black.ttf",
            "Teko-SemiBold.ttf",
        ] {
            add(&mut fonts, name);
        }
        assert_eq!(
            fonts.missing([("🔥", Family::Text)]),
            ["NotoEmoji-Bold.ttf"]
        );
        for name in ["NotoSansJP-ExtraBold.ttf", "NotoSansSymbols2-Regular.ttf"] {
            add(&mut fonts, name);
        }
        assert_eq!(
            fonts.missing([("👍", Family::Text)]),
            ["NotoEmoji-Bold.ttf"]
        );
        add(&mut fonts, "NotoEmoji-Bold.ttf");
        assert!(fonts.missing([("👍🏽 🔥", Family::Text)]).is_empty());
        // the heart Noto Emoji has too: Symbols 2 is still asked for, it comes first
        let mut emoji_only = FontSet::default();
        for name in [
            "NotoSans-ExtraBold.ttf",
            "NotoSans-Black.ttf",
            "Teko-SemiBold.ttf",
            "NotoEmoji-Bold.ttf",
        ] {
            add(&mut emoji_only, name);
        }
        assert_eq!(
            emoji_only.missing([("🔥 ❤", Family::Text)]),
            ["NotoSansJP-ExtraBold.ttf"]
        );
        add(&mut emoji_only, "NotoSansJP-ExtraBold.ttf");
        assert_eq!(
            emoji_only.missing([("🔥 ❤", Family::Text)]),
            ["NotoSansSymbols2-Regular.ttf"]
        );
        let shaped = fonts.shape("👍🏽", Family::Text);
        assert!(!shaped.is_empty());
        assert!(shaped
            .glyphs
            .iter()
            .all(|glyph| fonts.fonts[glyph.font].role == Role::Emoji));
    }
}
