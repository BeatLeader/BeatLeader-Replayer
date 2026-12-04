use super::tag::{
    hex_color, hex_digit, lowercase, to_float, trim_utf16, Tag, TagKind, TagName, Unit, ValueType,
};
use super::{
    Align, TextOptions, TmpFont, BOLD, HIGHLIGHT, ITALIC, LOWERCASE, SMALLCAPS, STRIKETHROUGH,
    SUBSCRIPT, SUPERSCRIPT, UNDERLINE, UPPERCASE, WORLD_SCALE,
};

/// TMP_Math.FLOAT_UNSET.
pub(super) const LINE_HEIGHT_UNSET: f64 = -32767.0;
pub(super) const WIDTH_UNSET: f64 = -1.0;

const NAMED_COLORS: [(&str, [f64; 4]); 10] = [
    ("red", [255.0, 0.0, 0.0, 255.0]),
    ("lightblue", [173.0, 216.0, 230.0, 255.0]),
    ("blue", [0.0, 0.0, 255.0, 255.0]),
    ("grey", [128.0, 128.0, 128.0, 255.0]),
    ("black", [0.0, 0.0, 0.0, 255.0]),
    ("green", [0.0, 255.0, 0.0, 255.0]),
    ("white", [255.0, 255.0, 255.0, 255.0]),
    ("orange", [255.0, 128.0, 0.0, 255.0]),
    ("purple", [160.0, 32.0, 240.0, 255.0]),
    ("yellow", [255.0, 235.0, 4.0, 255.0]),
];

/// `id` stands in for the page comparing the color arrays by reference.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Decoration {
    pub id: u32,
    pub color: Option<[f64; 3]>,
    pub alpha: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Highlight {
    pub id: u32,
    pub color: [f64; 4],
    /// Left, right, top, bottom.
    pub padding: [f64; 4],
}

pub(super) struct DecorationTags {
    pub current: Option<Decoration>,
    stack: Vec<Option<Decoration>>,
}

impl DecorationTags {
    fn new() -> DecorationTags {
        DecorationTags {
            current: None,
            stack: vec![None],
        }
    }
}

fn pop_to_base<T: Clone>(stack: &mut Vec<T>) -> T {
    if stack.len() > 1 {
        stack.pop();
    }
    stack.last().unwrap().clone()
}

pub(super) struct TagState<'a> {
    font: &'a TmpFont,
    options: &'a TextOptions,
    pub style: u32,
    style_stack: Vec<u32>,
    size_stack: Vec<f64>,
    pub current_size: f64,
    pub font_scale_multiplier: f64,
    pub baseline_offset: f64,
    baseline_stack: Vec<f64>,
    color_stack: Vec<(Option<[f64; 3]>, Option<f64>)>,
    pub color: Option<[f64; 3]>,
    pub alpha: Option<f64>,
    pub underline: DecorationTags,
    pub strikethrough: DecorationTags,
    highlight_stack: Vec<Highlight>,
    pub highlight: Option<Highlight>,
    pub italic_angle: f64,
    italic_stack: Vec<f64>,
    pub character_spacing: f64,
    pub mono_spacing: f64,
    pub duo_space: bool,
    pub line_height: f64,
    pub line_justification: Align,
    justification_stack: Vec<Align>,
    pub width: f64,
    pub tag_indent: f64,
    indent_stack: Vec<f64>,
    pub tag_line_indent: f64,
    pub glyph_scale: f64,
    pub glyph_rotation: f64,
    pub no_parse: bool,
    pub x_advance: f64,
    decoration_ids: u32,
    pub character_count: usize,
    pub previous_x_advance: Option<f64>,
}

impl<'a> TagState<'a> {
    pub fn new(font: &'a TmpFont, options: &'a TextOptions) -> TagState<'a> {
        TagState {
            font,
            options,
            style: options.style,
            style_stack: Vec::new(),
            size_stack: vec![options.font_size],
            current_size: options.font_size,
            font_scale_multiplier: 1.0,
            baseline_offset: 0.0,
            baseline_stack: Vec::new(),
            color_stack: vec![(None, None)],
            color: None,
            alpha: None,
            underline: DecorationTags::new(),
            strikethrough: DecorationTags::new(),
            highlight_stack: Vec::new(),
            highlight: None,
            italic_angle: font.italic_style,
            italic_stack: vec![font.italic_style],
            character_spacing: 0.0,
            mono_spacing: 0.0,
            duo_space: false,
            line_height: LINE_HEIGHT_UNSET,
            line_justification: options.align,
            justification_stack: vec![options.align],
            width: WIDTH_UNSET,
            tag_indent: 0.0,
            indent_stack: vec![0.0],
            tag_line_indent: 0.0,
            glyph_scale: 1.0,
            glyph_rotation: 0.0,
            no_parse: false,
            x_advance: 0.0,
            decoration_ids: 0,
            character_count: 0,
            previous_x_advance: None,
        }
    }

    fn push_style(&mut self, bit: u32) {
        self.style |= bit;
        self.style_stack.push(bit);
    }

    fn remove_style(&mut self, bit: u32) {
        if let Some(i) = self.style_stack.iter().rposition(|&pushed| pushed == bit) {
            self.style_stack.remove(i);
        }
        if !self.style_stack.contains(&bit) {
            self.style &= !bit;
        }
    }

    fn pop_style(&mut self, bit: u32) {
        if self.options.style & bit == 0 {
            self.remove_style(bit);
        }
    }

    fn push_color(&mut self, color: [f64; 4]) {
        self.color = Some([color[0], color[1], color[2]]);
        self.alpha = Some(color[3]);
        self.color_stack.push((self.color, self.alpha));
    }

    fn next_decoration_id(&mut self) -> u32 {
        self.decoration_ids += 1;
        self.decoration_ids
    }

    fn decoration(&mut self, kind: TagKind) -> (&mut DecorationTags, u32) {
        if kind == TagKind::Strikethrough {
            (&mut self.strikethrough, STRIKETHROUGH)
        } else {
            (&mut self.underline, UNDERLINE)
        }
    }

    fn pixels_or_font_units(&self, value: f64, unit: Unit) -> f64 {
        if unit == Unit::FontUnits {
            value * WORLD_SCALE * self.current_size
        } else {
            value * WORLD_SCALE
        }
    }

    fn indent_length(&self, value: f64, unit: Unit) -> f64 {
        match unit {
            Unit::Pixels => value * WORLD_SCALE,
            Unit::FontUnits => value * WORLD_SCALE * self.current_size,
            Unit::Percent => (self.options.rect[0] * value) / 100.0,
        }
    }

    /// TMP_Text.ValidateHtmlTag: true when the tag is accepted (its text is skipped).
    pub fn apply(&mut self, tag: &Tag) -> bool {
        let options = self.options;
        let font = self.font;
        let face = &font.face;
        let first = &tag.attributes[0];
        let value = first.value.as_deref();
        let number = || to_float(value);
        let unit = first.unit;
        let name = tag.name();
        if self.no_parse {
            if name == Some(TagName::END_NO_PARSE) {
                self.no_parse = false;
                return true;
            }
            return false;
        }
        if first.name.starts_with('#') {
            let units: Vec<u16> = first.name.encode_utf16().collect();
            let Some(color) = hex_color(&units) else {
                return false;
            };
            self.push_color(color);
            return true;
        }
        let Some(TagName { kind, closing }) = name else {
            return false;
        };
        let second = tag.attributes.get(1);
        match (kind, closing) {
            (TagKind::Bold, false) => self.push_style(BOLD),
            (TagKind::Bold, true) => self.pop_style(BOLD),
            (TagKind::Italic, false) => {
                self.push_style(ITALIC);
                // Math.trunc(toFloat(null)) = 0.
                let angle = second
                    .filter(|attribute| attribute.name == "angle")
                    .map(|attribute| to_float(attribute.value.as_deref()).unwrap_or(0.0).trunc());
                if angle.is_some_and(|angle| !(-180.0..=180.0).contains(&angle)) {
                    return false;
                }
                self.italic_angle = angle.unwrap_or(font.italic_style);
                self.italic_stack.push(self.italic_angle);
            }
            (TagKind::Italic, true) => {
                if options.style & ITALIC == 0 {
                    self.italic_angle = pop_to_base(&mut self.italic_stack);
                    self.remove_style(ITALIC);
                }
            }
            (TagKind::Strikethrough | TagKind::Underline, false) => {
                let tag_color = second
                    .filter(|attribute| attribute.name == "color")
                    .and_then(|attribute| hex_color(attribute.value.as_deref().unwrap_or(&[])));
                let id = self.next_decoration_id();
                let decoration = match tag_color {
                    Some(color) => Decoration {
                        id,
                        color: Some([color[0], color[1], color[2]]),
                        alpha: Some(self.alpha.unwrap_or(255.0).min(color[3])),
                    },
                    None => Decoration {
                        id,
                        color: self.color,
                        alpha: self.alpha,
                    },
                };
                let (tags, bit) = self.decoration(kind);
                tags.current = Some(decoration.clone());
                tags.stack.push(Some(decoration));
                self.push_style(bit);
            }
            (TagKind::Strikethrough | TagKind::Underline, true) => {
                let (tags, bit) = self.decoration(kind);
                tags.current = pop_to_base(&mut tags.stack);
                self.pop_style(bit);
            }
            (TagKind::Mark, false) => {
                self.push_style(HIGHLIGHT);
                let mut color = [255.0, 255.0, 0.0, 64.0];
                let mut padding = [0.0; 4];
                for attribute in &tag.attributes {
                    let value = attribute.value.as_deref().unwrap_or(&[]);
                    if attribute.name == "mark" && attribute.value_type == Some(ValueType::Color) {
                        color = hex_color(value).unwrap_or(color);
                    } else if attribute.name == "color" {
                        color = hex_color(value).unwrap_or([255.0; 4]);
                    } else if attribute.name == "padding" {
                        let sides: Option<Vec<f64>> = value
                            .split(|&c| c == u16::from(b','))
                            .map(|side| to_float(Some(trim_utf16(side))))
                            .collect();
                        let Some(sides) = sides.filter(|sides| sides.len() == 4) else {
                            return false;
                        };
                        for (k, side) in sides.into_iter().enumerate() {
                            padding[k] = side * options.font_size * 0.01 * WORLD_SCALE;
                        }
                    }
                }
                let color = [
                    color[0],
                    color[1],
                    color[2],
                    self.alpha.unwrap_or(255.0).min(color[3]),
                ];
                let highlight = Highlight {
                    id: self.next_decoration_id(),
                    color,
                    padding,
                };
                self.highlight = Some(highlight.clone());
                self.highlight_stack.push(highlight);
            }
            (TagKind::Mark, true) => {
                if options.style & HIGHLIGHT == 0 {
                    self.highlight_stack.pop();
                    self.highlight = self.highlight_stack.last().cloned();
                    self.remove_style(HIGHLIGHT);
                }
            }
            (TagKind::Subscript | TagKind::Superscript, false) => {
                let (size, offset, bit) = if kind == TagKind::Subscript {
                    (face.subscript_size, face.subscript_offset, SUBSCRIPT)
                } else {
                    (face.superscript_size, face.superscript_offset, SUPERSCRIPT)
                };
                self.font_scale_multiplier *= if size > 0.0 { size } else { 1.0 };
                self.baseline_stack.push(self.baseline_offset);
                let scale = (self.current_size / face.point_size) * face.scale * WORLD_SCALE;
                self.baseline_offset += offset * scale * self.font_scale_multiplier;
                self.push_style(bit);
            }
            (TagKind::Subscript | TagKind::Superscript, true) => {
                let (size, bit) = if kind == TagKind::Subscript {
                    (face.subscript_size, SUBSCRIPT)
                } else {
                    (face.superscript_size, SUPERSCRIPT)
                };
                if self.style & bit != 0 {
                    if self.font_scale_multiplier < 1.0 {
                        // baselineStack.pop() || 0
                        self.baseline_offset = self
                            .baseline_stack
                            .pop()
                            .filter(|offset| *offset != 0.0 && !offset.is_nan())
                            .unwrap_or(0.0);
                        self.font_scale_multiplier /= if size > 0.0 { size } else { 1.0 };
                    }
                    self.remove_style(bit);
                }
            }
            (TagKind::FontWeight, false) => return number().is_some(),
            (TagKind::FontWeight | TagKind::Position, true)
            | (TagKind::Page, false)
            | (TagKind::NoBreak | TagKind::Anchor | TagKind::Link | TagKind::Action, _) => {}
            (TagKind::Position, false) => {
                let Some(value) = number() else {
                    return false;
                };
                self.x_advance = match unit {
                    Unit::Pixels => value * WORLD_SCALE,
                    Unit::FontUnits => value * self.current_size * WORLD_SCALE,
                    Unit::Percent => (options.rect[0] * value) / 100.0,
                };
            }
            (TagKind::VerticalOffset, false) => {
                let Some(value) = number().filter(|_| unit != Unit::Percent) else {
                    return false;
                };
                self.baseline_offset = self.pixels_or_font_units(value, unit);
            }
            (TagKind::VerticalOffset, true) => self.baseline_offset = 0.0,
            (TagKind::Size, false) => {
                let Some(size) = number() else {
                    return false;
                };
                let relative = value
                    .and_then(|value| value.first())
                    .is_some_and(|&c| c == u16::from(b'+') || c == u16::from(b'-'));
                self.current_size = match unit {
                    Unit::Pixels if relative => options.font_size + size,
                    Unit::Pixels => size,
                    Unit::FontUnits => options.font_size * size,
                    Unit::Percent => (options.font_size * size) / 100.0,
                };
                self.size_stack.push(self.current_size);
            }
            (TagKind::Size, true) => self.current_size = pop_to_base(&mut self.size_stack),
            (TagKind::Space, false) => {
                let Some(value) = number().filter(|_| unit != Unit::Percent) else {
                    return false;
                };
                self.x_advance += self.pixels_or_font_units(value, unit);
            }
            (TagKind::Alpha, false) => {
                let Some(value) = value.filter(|value| value.len() == 3) else {
                    return false;
                };
                self.alpha = Some(hex_digit(value[1]) * 16.0 + hex_digit(value[2]));
            }
            (TagKind::Align, false) => {
                let Ok(align) = lowercase(value.unwrap_or(&[])).parse::<Align>() else {
                    return false;
                };
                self.line_justification = align;
                self.justification_stack.push(align);
            }
            (TagKind::Align, true) => {
                self.line_justification = pop_to_base(&mut self.justification_stack)
            }
            (TagKind::Width, false) => {
                let Some(value) = number().filter(|_| unit != Unit::FontUnits) else {
                    return false;
                };
                self.width = if unit == Unit::Pixels {
                    value * WORLD_SCALE
                } else {
                    (options.rect[0] * value) / 100.0
                };
            }
            (TagKind::Width, true) => self.width = WIDTH_UNSET,
            (TagKind::Color, false) => {
                let color = if first.value_type == Some(ValueType::Color) {
                    hex_color(value.unwrap_or(&[]))
                } else {
                    let name = lowercase(value.unwrap_or(&[]));
                    NAMED_COLORS
                        .iter()
                        .find(|(named, _)| *named == name)
                        .map(|(_, color)| *color)
                };
                let Some(color) = color else {
                    return false;
                };
                self.push_color(color);
            }
            (TagKind::Color, true) => {
                (self.color, self.alpha) = pop_to_base(&mut self.color_stack);
            }
            (TagKind::CharacterSpacing, false) => {
                let Some(value) = number().filter(|_| unit != Unit::Percent) else {
                    return false;
                };
                self.character_spacing = self.pixels_or_font_units(value, unit);
            }
            (TagKind::CharacterSpacing, true) => {
                if self.character_count > 0 {
                    self.x_advance -= self.character_spacing;
                    self.previous_x_advance = Some(self.x_advance);
                }
                self.character_spacing = 0.0;
            }
            (TagKind::Monospace, false) => {
                let Some(value) = number().filter(|_| unit != Unit::Percent) else {
                    return false;
                };
                self.mono_spacing = self.pixels_or_font_units(value, unit);
                if let Some(duospace) = second.filter(|attribute| attribute.name == "duospace") {
                    // toFloat(null) !== 0
                    self.duo_space = to_float(duospace.value.as_deref()) != Some(0.0);
                }
            }
            (TagKind::Monospace, true) => {
                self.mono_spacing = 0.0;
                self.duo_space = false;
            }
            (TagKind::Indent, false) => {
                let Some(value) = number() else {
                    return false;
                };
                self.tag_indent = self.indent_length(value, unit);
                self.indent_stack.push(self.tag_indent);
                self.x_advance = self.tag_indent;
            }
            (TagKind::Indent, true) => self.tag_indent = pop_to_base(&mut self.indent_stack),
            (TagKind::LineIndent, false) => {
                let Some(value) = number() else {
                    return false;
                };
                self.tag_line_indent = self.indent_length(value, unit);
                self.x_advance += self.tag_line_indent;
            }
            (TagKind::LineIndent, true) => self.tag_line_indent = 0.0,
            (TagKind::Lowercase, false) => self.push_style(LOWERCASE),
            (TagKind::Uppercase, false) => self.push_style(UPPERCASE),
            (TagKind::SmallCaps, false) => self.push_style(SMALLCAPS),
            (TagKind::Lowercase, true) => self.pop_style(LOWERCASE),
            (TagKind::Uppercase, true) => self.pop_style(UPPERCASE),
            (TagKind::SmallCaps, true) => self.pop_style(SMALLCAPS),
            (TagKind::LineHeight, false) => {
                let Some(value) = number() else {
                    return false;
                };
                self.line_height = match unit {
                    Unit::Pixels => value * WORLD_SCALE,
                    Unit::FontUnits => value * WORLD_SCALE * self.current_size,
                    Unit::Percent => {
                        (face.line_height * value) / 100.0
                            * ((self.current_size / face.point_size) * face.scale * WORLD_SCALE)
                    }
                };
            }
            (TagKind::LineHeight, true) => self.line_height = LINE_HEIGHT_UNSET,
            (TagKind::NoParse, false) => self.no_parse = true,
            (TagKind::Scale, false) => {
                let Some(value) = number() else {
                    return false;
                };
                self.glyph_scale = value;
            }
            (TagKind::Scale, true) => self.glyph_scale = 1.0,
            (TagKind::Rotate, false) => {
                let Some(value) = number() else {
                    return false;
                };
                self.glyph_rotation = value;
            }
            (TagKind::Rotate, true) => self.glyph_rotation = 0.0,
            (TagKind::Margin | TagKind::MarginSide, false) => return first.value_type.is_some(),
            (TagKind::Margin, true) => {}
            _ => return false,
        }
        true
    }
}
