use super::rich_text::{Decoration, Highlight, TagState, LINE_HEIGHT_UNSET, WIDTH_UNSET};
use super::tag::{parse_tag, TagName};
use super::{
    Align, Glyph, TextOptions, TmpFont, VAlign, BOLD, HIGHLIGHT, ITALIC, LOWERCASE, SMALLCAPS,
    STRIKETHROUGH, UNDERLINE, UPPERCASE, WORLD_SCALE,
};

/// TMP's k_LargeNegativeFloat / k_LargePositiveFloat.
const LARGE_NEGATIVE: f64 = -32767.0;
const LARGE_POSITIVE: f64 = 32767.0;
const SPACE: u32 = 32;
const TAB: u32 = 9;
const LINE_FEED: u32 = 10;
const VERTICAL_TAB: u32 = 11;
const CARRIAGE_RETURN: u32 = 13;
const SUBSTITUTE: u32 = 26;
const LESS_THAN: u32 = 60;
const LINE_SEPARATOR: u32 = 0x2028;
const PARAGRAPH_SEPARATOR: u32 = 0x2029;
const SOFT_HYPHEN: u32 = 173;
const END_OF_TEXT: u32 = 3;
const SMALL_CAPS_SCALE: f64 = 0.8;

pub(super) fn is_whitespace(c: u32) -> bool {
    matches!(
        c,
        32 | 9 | 10 | 11 | 12 | 13 | 160 | 0x2028 | 0x2029 | 0x1680 | 0x202f | 0x205f | 0x3000
    ) || (0x2000..=0x200a).contains(&c)
}

pub(super) fn to_upper(code: u32) -> u32 {
    char::from_u32(code).map_or(code, |c| {
        c.to_uppercase().next().map_or(code, |upper| upper as u32)
    })
}

pub(super) fn to_lower(code: u32) -> u32 {
    char::from_u32(code).map_or(code, |c| {
        c.to_lowercase().next().map_or(code, |lower| lower as u32)
    })
}

/// `ch !== ch.toUpperCase()` for one code point.
fn has_upper(code: u32) -> bool {
    char::from_u32(code).is_some_and(|c| {
        let upper: String = c.to_uppercase().collect();
        upper != c.to_string()
    })
}

#[derive(Clone, Debug)]
pub(super) struct LaidChar {
    pub code: u32,
    pub visible: bool,
    /// [TL, BL, TR, BR].
    pub corners: [[f64; 2]; 4],
    pub glyph: Glyph,
    /// [`TmpFont::face_font`]'s index.
    pub font: usize,
    pub bold: bool,
    pub scale: f64,
    pub point_size: f64,
    pub color: Option<[f64; 3]>,
    pub alpha: Option<f64>,
    pub underline: Option<Decoration>,
    pub strikethrough: Option<Decoration>,
    pub highlight: Option<Highlight>,
    pub baseline: f64,
    alignment: Align,
    x_advance: f64,
    pub ascender: f64,
    pub descender: f64,
    adjusted_ascender: f64,
}

#[derive(Clone, Debug)]
pub(super) struct Line {
    pub first: usize,
    pub last: usize,
    max_advance: f64,
    ascender: f64,
    descender: f64,
    alignment: Align,
    width: f64,
}

pub(super) struct Layout {
    pub chars: Vec<LaidChar>,
    pub lines: Vec<Line>,
}

struct LineState {
    offset: f64,
    max_ascender: f64,
    max_descender: f64,
    start_ascender: f64,
    first: usize,
    number: u32,
}

struct Layouter<'a> {
    font: &'a TmpFont,
    options: &'a TextOptions,
    tags: TagState<'a>,
    chars: Vec<LaidChar>,
    lines: Vec<Line>,
    line: LineState,
    last_spacing: f64,
    max_cap_height: f64,
    base_scale: f64,
    spacing_unit: f64,
    line_gap: f64,
}

impl Layouter<'_> {
    fn end_line(&mut self, last: usize, is_break: bool) {
        let first = self.line.first;
        let delta = self.line.max_ascender - self.line.start_ascender;
        if self.line.offset > 0.0
            && delta.abs() > 0.01
            && self.tags.line_height == LINE_HEIGHT_UNSET
        {
            for c in self.chars.iter_mut().take(last + 1).skip(first) {
                for corner in c.corners.iter_mut() {
                    corner[1] -= delta;
                }
                c.baseline -= delta;
                c.ascender -= delta;
                c.descender -= delta;
            }
            self.line.offset += delta;
        }
        let last_visible = (first..=last)
            .rev()
            .find(|&k| self.chars.get(k).is_some_and(|c| c.visible));
        let last_char = self.chars.get(last_visible.unwrap_or(last));
        let rect_width = self.options.rect[0];
        self.lines.push(Line {
            first,
            last,
            max_advance: last_char.map_or(0.0, |c| c.x_advance - self.last_spacing),
            ascender: self.line.max_ascender - self.line.offset,
            descender: self.line.max_descender - self.line.offset,
            alignment: self
                .chars
                .get(first)
                .map_or(self.tags.line_justification, |c| c.alignment),
            width: if self.tags.width != WIDTH_UNSET {
                (rect_width + 0.0001).min(self.tags.width)
            } else {
                rect_width + 0.0001
            },
        });
        if !is_break {
            return;
        }
        self.line.number += 1;
        self.line.first = last + 1;
        let adjusted = self
            .chars
            .get(last)
            .map_or(self.line.max_ascender, |c| c.adjusted_ascender);
        if self.tags.line_height == LINE_HEIGHT_UNSET {
            self.line.offset += -self.line.max_descender
                + adjusted
                + self.line_gap * self.base_scale
                + self.options.line_spacing * self.spacing_unit;
        } else {
            self.line.offset +=
                self.tags.line_height + self.options.line_spacing * self.spacing_unit;
        }
        self.line.max_ascender = LARGE_NEGATIVE;
        self.line.max_descender = LARGE_POSITIVE;
        self.line.start_ascender = adjusted;
        self.tags.x_advance = self.tags.tag_line_indent + self.tags.tag_indent;
    }

    fn place(&mut self, code: u32) -> Option<u32> {
        let tags = &mut self.tags;
        let mut code = code;
        let mut small_caps = 1.0;
        if tags.style & UPPERCASE != 0 {
            code = to_upper(code);
        } else if tags.style & LOWERCASE != 0 {
            code = to_lower(code);
        } else if tags.style & SMALLCAPS != 0 && has_upper(code) {
            small_caps = SMALL_CAPS_SCALE;
            code = to_upper(code);
        }
        // TMP's missing-character chain ends at a space.
        let lookup = if code == LINE_FEED || code == CARRIAGE_RETURN {
            SPACE
        } else {
            code
        };
        let (font_index, font, glyph, shown) = match self.font.find(lookup) {
            Some((index, font, glyph)) => (index, font, glyph, code),
            None => (0, self.font, self.font.glyph(SPACE)?, SPACE),
        };
        let face = &font.face;
        let padding = font.padding;
        let element_scale =
            (tags.current_size * small_caps) / face.point_size * face.scale * WORLD_SCALE;
        let scale = element_scale * tags.font_scale_multiplier * glyph.scale;
        let white = is_whitespace(shown);
        let bold = tags.style & BOLD != 0;
        let character_spacing = self.options.character_spacing;
        let mut mono_offset = 0.0;
        let duo = tags.duo_space && (shown == 46 || shown == 58 || shown == 44);
        if tags.mono_spacing != 0.0 {
            mono_offset = (if duo {
                tags.mono_spacing / 4.0
            } else {
                tags.mono_spacing / 2.0
            }) - (glyph.width / 2.0 + glyph.bearing_x) * scale;
            tags.x_advance += mono_offset;
        }
        let style_padding = if bold {
            font.bold_padding
        } else {
            (font.normal_style / 4.0) * font.gradient_scale * font.scale_ratio_a
        };
        let bold_spacing = if bold { font.bold_spacing } else { 0.0 };
        let baseline = face.baseline * element_scale * tags.font_scale_multiplier * face.scale;
        let left =
            tags.x_advance + (glyph.bearing_x * tags.glyph_scale - padding - style_padding) * scale;
        let top = baseline + (glyph.bearing_y + padding) * scale - self.line.offset
            + tags.baseline_offset;
        let bottom = top - (glyph.height + padding * 2.0) * scale;
        let right =
            left + (glyph.width * tags.glyph_scale + padding * 2.0 + style_padding * 2.0) * scale;
        let mut corners = [[left, top], [left, bottom], [right, top], [right, bottom]];
        if tags.style & ITALIC != 0 {
            let shear = tags.italic_angle * 0.01;
            let shear_center = ((face.cap_line - (face.baseline + tags.baseline_offset)) / 2.0)
                * tags.font_scale_multiplier
                * face.scale;
            let top_shear =
                shear * ((glyph.bearing_y + padding + style_padding - shear_center) * scale);
            let bottom_shear = shear
                * ((glyph.bearing_y - glyph.height - padding - style_padding - shear_center)
                    * scale);
            corners[0][0] += top_shear;
            corners[2][0] += top_shear;
            corners[1][0] += bottom_shear;
            corners[3][0] += bottom_shear;
        }
        if tags.glyph_rotation != 0.0 {
            let center_x = (corners[2][0] + corners[1][0]) / 2.0;
            let center_y = (corners[2][1] + corners[1][1]) / 2.0;
            let angle = (tags.glyph_rotation * std::f64::consts::PI) / 180.0;
            // V8's Math.cos / sin are fdlibm's.
            let (cos, sin) = (libm::cos(angle), libm::sin(angle));
            for corner in corners.iter_mut() {
                let x = corner[0] - center_x;
                let y = corner[1] - center_y;
                corner[0] = center_x + x * cos - y * sin;
                corner[1] = center_y + x * sin + y * cos;
            }
        }
        let ascender = (face.ascent_line * scale) / small_caps + tags.baseline_offset;
        let descender = (face.descent_line * scale) / small_caps + tags.baseline_offset;
        let mut adjusted_ascender = ascender;
        let mut adjusted_descender = descender;
        let first_in_line = self.chars.len() == self.line.first;
        let mut laid = LaidChar {
            code: shown,
            visible: !white && shown != SOFT_HYPHEN && shown != END_OF_TEXT,
            corners,
            glyph,
            font: font_index,
            bold,
            scale,
            point_size: tags.current_size,
            color: tags.color,
            alpha: tags.alpha,
            underline: if tags.style & UNDERLINE != 0 {
                tags.underline.current.clone()
            } else {
                None
            },
            strikethrough: if tags.style & STRIKETHROUGH != 0 {
                tags.strikethrough.current.clone()
            } else {
                None
            },
            highlight: if tags.style & HIGHLIGHT != 0 {
                tags.highlight.clone()
            } else {
                None
            },
            baseline: baseline - self.line.offset + tags.baseline_offset,
            alignment: tags.line_justification,
            x_advance: 0.0,
            ascender: 0.0,
            descender: 0.0,
            adjusted_ascender: 0.0,
        };
        if first_in_line || !white {
            if tags.baseline_offset != 0.0 {
                adjusted_ascender = ((ascender - tags.baseline_offset)
                    / tags.font_scale_multiplier)
                    .max(adjusted_ascender);
                adjusted_descender = ((descender - tags.baseline_offset)
                    / tags.font_scale_multiplier)
                    .min(adjusted_descender);
            }
            self.line.max_ascender = adjusted_ascender.max(self.line.max_ascender);
            self.line.max_descender = adjusted_descender.min(self.line.max_descender);
            laid.adjusted_ascender = adjusted_ascender;
            laid.ascender = ascender - self.line.offset;
            laid.descender = descender - self.line.offset;
        } else {
            laid.adjusted_ascender = self.line.max_ascender;
            laid.ascender = self.line.max_ascender - self.line.offset;
            laid.descender = self.line.max_descender - self.line.offset;
        }
        if self.line.number == 0 && (first_in_line || !white) {
            self.max_cap_height = self
                .max_cap_height
                .max((face.cap_line * scale) / small_caps);
        }
        let spacing_unit = self.spacing_unit;
        if code == TAB {
            let tab = face.tab_width * font.tab_size * scale;
            let next_stop = (tags.x_advance / tab).ceil() * tab;
            tags.x_advance = if next_stop > tags.x_advance {
                next_stop
            } else {
                tags.x_advance + tab
            };
        } else if tags.mono_spacing != 0.0 {
            let mono_advance = if duo {
                tags.mono_spacing / 2.0 - mono_offset
            } else {
                tags.mono_spacing - mono_offset
            };
            tags.x_advance += mono_advance
                + (font.normal_spacing_offset + character_spacing) * spacing_unit
                + tags.character_spacing;
        } else {
            tags.x_advance += glyph.advance * tags.glyph_scale * scale
                + (font.normal_spacing_offset + character_spacing + bold_spacing) * spacing_unit
                + tags.character_spacing;
        }
        laid.x_advance = tags.x_advance;
        self.last_spacing = (font.normal_spacing_offset + character_spacing + bold_spacing)
            * spacing_unit
            + tags.character_spacing;
        if code == CARRIAGE_RETURN {
            tags.x_advance = tags.tag_indent;
        }
        self.chars.push(laid);
        Some(code)
    }

    fn run(&mut self, code_points: &[u32]) -> Option<()> {
        let mut i = 0;
        while i < code_points.len() {
            let mut code = code_points[i];
            if code == SUBSTITUTE {
                i += 1;
                continue;
            }
            if self.options.rich_text && code == LESS_THAN {
                if let Some(tag) = parse_tag(code_points, i + 1) {
                    if tag.name() == Some(TagName::LINE_BREAK) && !self.tags.no_parse {
                        code = LINE_FEED;
                        i = tag.end;
                    } else {
                        self.tags.character_count = self.chars.len();
                        self.tags.previous_x_advance = None;
                        let accepted = self.tags.apply(&tag);
                        if let Some(x_advance) = self.tags.previous_x_advance.take() {
                            self.chars.last_mut().unwrap().x_advance = x_advance;
                        }
                        if accepted {
                            i = tag.end + 1;
                            continue;
                        }
                    }
                }
            }
            let code = self.place(code)?;
            let last = self.chars.len() - 1;
            if matches!(
                code,
                LINE_FEED | VERTICAL_TAB | LINE_SEPARATOR | PARAGRAPH_SEPARATOR
            ) {
                self.end_line(last, true);
            } else if i == code_points.len() - 1 {
                self.end_line(last, false);
            }
            i += 1;
        }
        Some(())
    }

    fn align(&mut self) {
        let options = self.options;
        let [rect_width, rect_height] = options.rect;
        let left = -rect_width / 2.0 + options.offset[0];
        let center_y = options.offset[1];
        let (first, last) = (&self.lines[0], &self.lines[self.lines.len() - 1]);
        let y = match options.v_align {
            VAlign::Top => center_y + rect_height / 2.0 - first.ascender,
            VAlign::Bottom => center_y - rect_height / 2.0 - last.descender,
            VAlign::Middle => center_y - (first.ascender + last.descender) / 2.0,
            VAlign::Baseline => center_y,
            VAlign::Capline => center_y - self.max_cap_height / 2.0,
        };
        for line in &self.lines {
            let mut x = left;
            let width = line.width;
            match line.alignment {
                Align::Center => x += width / 2.0 - line.max_advance / 2.0,
                Align::Right => x += width - line.max_advance,
                _ => {}
            }
            for c in self.chars.iter_mut().take(line.last + 1).skip(line.first) {
                for corner in c.corners.iter_mut() {
                    corner[0] += x;
                    corner[1] += y;
                }
                c.baseline += y;
                c.ascender += y;
                c.descender += y;
            }
        }
    }
}

impl Layout {
    pub fn run(text: &str, font: &TmpFont, options: &TextOptions) -> Option<Layout> {
        let face = &font.face;
        let source = if options.parse_control_characters {
            text.replace("\\n", "\n")
                .replace("\\r", "\r")
                .replace("\\t", "\t")
        } else {
            text.to_owned()
        };
        let code_points: Vec<u32> = source.chars().map(|c| c as u32).collect();
        let mut layouter = Layouter {
            font,
            options,
            tags: TagState::new(font, options),
            chars: Vec::new(),
            lines: Vec::new(),
            line: LineState {
                offset: 0.0,
                max_ascender: LARGE_NEGATIVE,
                max_descender: LARGE_POSITIVE,
                start_ascender: 0.0,
                first: 0,
                number: 0,
            },
            last_spacing: 0.0,
            max_cap_height: 0.0,
            base_scale: (options.font_size / face.point_size) * face.scale * WORLD_SCALE,
            spacing_unit: options.font_size * 0.01 * WORLD_SCALE,
            line_gap: face.line_height - (face.ascent_line - face.descent_line),
        };
        layouter.run(&code_points)?;
        if layouter.chars.is_empty() {
            return None;
        }
        let last = layouter.chars.len() - 1;
        if layouter.lines.last().is_none_or(|line| line.last != last) {
            layouter.end_line(last, false);
        }
        layouter.align();
        Some(Layout {
            chars: layouter.chars,
            lines: layouter.lines,
        })
    }
}
