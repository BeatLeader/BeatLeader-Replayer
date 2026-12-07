//! Packed JSON, how TARF recordings store the JSON files of their map ("Map files" in TARF/README.md in the
//! TournamentAssistant repository): a string table, then columns, the values of one key from every object of a list
//! stored together. Adapted from ServerBP/chroviewer src/core/replay/packed-json.ts (GPL-3.0-or-later) by way of the
//! page's TypeScript port; the result is the JSON text the page wrote (JSON.stringify: an object's integer keys first,
//! non-finite numbers as null).

use std::cmp::Ordering;
use std::fmt;

use bsr_shell_core::json::{obj_set, Json, Object};

const NUMBER: u8 = 0;
const STRING: u8 = 1;
const LIST: u8 = 2;
const OBJECT: u8 = 3;
const LITERAL: u8 = 4;
const MIXED: u8 = 5;
const FRACTION: u8 = 0;
const FLOAT: u8 = 1;
const DOUBLE: u8 = 2;
const POSITIONAL: u8 = 0;
const FLAT: u8 = 1;
// Every value but an object takes at least a byte. Real 36 MB maps: up to 2.4 million values, no empty objects.
const MAX_VALUES: u64 = 1 << 24;
const VALUES_PER_BYTE: u64 = 4;
// Varints up to this many bytes fit a double exactly.
const EXACT_VARINT_BYTES: usize = 7;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackedJsonError {
    Truncated,
    CountTooLarge,
    VarintTooLong,
    StringIndex,
    TextTooLong,
    TooManyValues,
    UnknownKind(u8),
    UnknownLiteral(u8),
    UnknownForm(u8),
    UnknownLayout(u8),
    DenominatorZero,
    ListLength,
    GroupNotNumber,
    DataAfterRoot,
}

impl fmt::Display for PackedJsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PackedJsonError::Truncated => write!(f, "packed JSON is truncated"),
            PackedJsonError::CountTooLarge => write!(f, "packed JSON count is too large"),
            PackedJsonError::VarintTooLong => write!(f, "packed JSON varint is too long"),
            PackedJsonError::StringIndex => write!(f, "packed JSON string index is out of range"),
            PackedJsonError::TextTooLong => write!(f, "packed JSON text is too long"),
            PackedJsonError::TooManyValues => write!(f, "packed JSON has too many values"),
            PackedJsonError::UnknownKind(kind) => write!(f, "unknown packed JSON kind {kind}"),
            PackedJsonError::UnknownLiteral(n) => write!(f, "unknown packed JSON literal {n}"),
            PackedJsonError::UnknownForm(n) => write!(f, "unknown packed JSON number form {n}"),
            PackedJsonError::UnknownLayout(n) => write!(f, "unknown packed JSON list layout {n}"),
            PackedJsonError::DenominatorZero => write!(f, "packed JSON denominator is 0"),
            PackedJsonError::ListLength => write!(f, "packed JSON list length is out of range"),
            PackedJsonError::GroupNotNumber => write!(f, "packed JSON group value is not a number"),
            PackedJsonError::DataAfterRoot => {
                write!(f, "packed JSON has data after its last value")
            }
        }
    }
}

impl std::error::Error for PackedJsonError {}

type Result<T> = std::result::Result<T, PackedJsonError>;

/// The JSON text of packed JSON. `max_text`: the most UTF-16 code units of strings and keys, every reference to a
/// stored string counted.
pub fn unpack(data: &[u8], max_text: u64) -> Result<String> {
    let mut reader = Reader {
        data,
        offset: 0,
        value_count: 0,
        max_values: MAX_VALUES.min(VALUES_PER_BYTE * data.len() as u64),
        text_length: 0,
        max_text,
        strings: Vec::new(),
    };
    let string_count = reader.count()?;
    for _ in 0..string_count {
        let length = reader.count()?;
        let bytes = reader.bytes(length)?;
        // TextDecoder: U+FFFD for invalid sequences, a leading byte order mark dropped
        let text = String::from_utf8_lossy(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes))
            .into_owned();
        let units = text.encode_utf16().count() as u64;
        reader.strings.push((text, units));
    }
    let root = reader.column(1)?.pop();
    if reader.offset != data.len() {
        return Err(PackedJsonError::DataAfterRoot);
    }
    Ok(root.unwrap_or(Json::Null).stringify())
}

struct Reader<'a> {
    data: &'a [u8],
    offset: usize,
    value_count: u64,
    max_values: u64,
    text_length: u64,
    max_text: u64,
    /// Each with its length in UTF-16 code units.
    strings: Vec<(String, u64)>,
}

impl<'a> Reader<'a> {
    fn remaining(&self) -> u64 {
        (self.data.len() - self.offset) as u64
    }

    fn byte(&mut self) -> Result<u8> {
        let byte = *self
            .data
            .get(self.offset)
            .ok_or(PackedJsonError::Truncated)?;
        self.offset += 1;
        Ok(byte)
    }

    fn bytes(&mut self, length: u64) -> Result<&'a [u8]> {
        if length > self.remaining() {
            return Err(PackedJsonError::Truncated);
        }
        let bytes = &self.data[self.offset..self.offset + length as usize];
        self.offset += length as usize;
        Ok(bytes)
    }

    /// An unsigned varint of up to 5 bytes.
    fn count(&mut self) -> Result<u64> {
        let mut value = 0;
        for length in 0..5 {
            let byte = self.byte()?;
            value += u64::from(byte & 0x7f) << (7 * length);
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(PackedJsonError::CountTooLarge)
    }

    /// A zigzag varint added to `base`. Longer varints may not fit a double exactly: those are added up as integers
    /// and rounded once.
    fn signed(&mut self, base: f64) -> Result<f64> {
        let start = self.offset;
        let mut value = 0.0;
        let mut multiplier = 1.0;
        for _ in 0..EXACT_VARINT_BYTES {
            let byte = self.byte()?;
            value += f64::from(byte & 0x7f) * multiplier;
            if byte & 0x80 == 0 {
                let half = if value % 2.0 == 0.0 {
                    value / 2.0
                } else {
                    -(value + 1.0) / 2.0
                };
                return Ok(base + half);
            }
            multiplier *= 128.0;
        }
        self.offset = start;
        let mut zigzag: u128 = 0;
        let mut shift = 0;
        loop {
            if shift > 63 {
                return Err(PackedJsonError::VarintTooLong);
            }
            let byte = self.byte()?;
            zigzag |= u128::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                break;
            }
            shift += 7;
        }
        let delta = ((zigzag >> 1) as i128) ^ -((zigzag & 1) as i128);
        Ok((base as i128 + delta) as f64)
    }

    fn string(&mut self) -> Result<usize> {
        let index = self.count()?;
        usize::try_from(index)
            .ok()
            .filter(|&i| i < self.strings.len())
            .ok_or(PackedJsonError::StringIndex)
    }

    fn text(&mut self, length: u64) -> Result<()> {
        self.text_length += length;
        if self.text_length > self.max_text {
            return Err(PackedJsonError::TextTooLong);
        }
        Ok(())
    }

    fn integers(&mut self, count: usize) -> Result<Vec<f64>> {
        let delta = self.byte()? == 1;
        let mut previous = 0.0;
        (0..count)
            .map(|_| {
                previous = self.signed(if delta { previous } else { 0.0 })?;
                Ok(previous)
            })
            .collect()
    }

    fn column(&mut self, count: u64) -> Result<Vec<Json>> {
        self.value_count += count;
        if self.value_count > self.max_values {
            return Err(PackedJsonError::TooManyValues);
        }
        // at most MAX_VALUES from here
        let count = count as usize;
        let kind = self.byte()?;
        if kind != OBJECT && count as u64 > self.remaining() {
            return Err(PackedJsonError::Truncated);
        }
        match kind {
            NUMBER => self.numbers(count),
            STRING => (0..count)
                .map(|_| {
                    let index = self.string()?;
                    let (text, units) = &self.strings[index];
                    let value = Json::Str(text.clone());
                    let units = *units;
                    self.text(units)?;
                    Ok(value)
                })
                .collect(),
            LIST => self.lists(count),
            OBJECT => self.objects(count),
            LITERAL => self
                .bytes(count as u64)?
                .iter()
                .map(|&literal| match literal {
                    0 => Ok(Json::Null),
                    1 => Ok(Json::Bool(false)),
                    2 => Ok(Json::Bool(true)),
                    other => Err(PackedJsonError::UnknownLiteral(other)),
                })
                .collect(),
            MIXED => self.mixed(count),
            other => Err(PackedJsonError::UnknownKind(other)),
        }
    }

    fn mixed(&mut self, count: usize) -> Result<Vec<Json>> {
        let kinds = self.bytes(count as u64)?;
        let mut parts: Vec<std::vec::IntoIter<Json>> = Vec::new();
        for part in 0..MIXED {
            let n = kinds.iter().filter(|&&k| k == part).count();
            let values = if n > 0 {
                self.column(n as u64)?
            } else {
                Vec::new()
            };
            parts.push(values.into_iter());
        }
        kinds
            .iter()
            .map(|&kind| {
                parts
                    .get_mut(usize::from(kind))
                    .and_then(Iterator::next)
                    .ok_or(PackedJsonError::UnknownKind(kind))
            })
            .collect()
    }

    fn numbers(&mut self, count: usize) -> Result<Vec<Json>> {
        let denominator = self.count()? as f64;
        if denominator == 0.0 {
            return Err(PackedJsonError::DenominatorZero);
        }
        let forms = if self.byte()? == 1 {
            self.bytes(count as u64)?.to_vec()
        } else {
            vec![FRACTION; count]
        };
        let (mut fractions, mut floats, mut doubles) = (0, 0, 0);
        for &form in &forms {
            match form {
                FRACTION => fractions += 1,
                FLOAT => floats += 1,
                DOUBLE => doubles += 1,
                other => return Err(PackedJsonError::UnknownForm(other)),
            }
        }
        let numerators = self.integers(fractions)?;
        let floats = self.bytes(4 * floats as u64)?;
        let doubles = self.bytes(8 * doubles as u64)?;
        let mut numerators = numerators.into_iter();
        let mut floats = floats.as_chunks::<4>().0.iter();
        let mut doubles = doubles.as_chunks::<8>().0.iter();
        // the forms were counted: each float and double is there
        Ok(forms
            .iter()
            .map(|&form| {
                Json::Num(match form {
                    FRACTION => {
                        let numerator = numerators.next().unwrap_or(0.0);
                        // Whole numbers are exact, everything else is the float Beat Saber reads.
                        if numerator % denominator == 0.0 {
                            numerator / denominator
                        } else {
                            f64::from((numerator / denominator) as f32)
                        }
                    }
                    FLOAT => f64::from(f32::from_le_bytes(*floats.next().unwrap())),
                    _ => f64::from_le_bytes(*doubles.next().unwrap()),
                })
            })
            .collect())
    }

    fn lists(&mut self, count: usize) -> Result<Vec<Json>> {
        let lengths = self.integers(count)?;
        if lengths
            .iter()
            .any(|&length| length < 0.0 || length > MAX_VALUES as f64)
        {
            return Err(PackedJsonError::ListLength);
        }
        let lengths: Vec<u64> = lengths.into_iter().map(|length| length as u64).collect();
        let mut lists: Vec<Vec<Json>> = lengths.iter().map(|_| Vec::new()).collect();
        let total: u64 = lengths.iter().sum();
        if total == 0 {
            return Ok(lists.into_iter().map(Json::Arr).collect());
        }
        match self.byte()? {
            FLAT => {
                let mut items = self.column(total)?.into_iter();
                for (list, &length) in lists.iter_mut().zip(&lengths) {
                    list.extend(items.by_ref().take(length as usize));
                }
            }
            POSITIONAL => {
                let mut open: Vec<usize> = (0..count).filter(|&i| lengths[i] > 0).collect();
                let mut position = 1;
                while !open.is_empty() {
                    for (item, &i) in self.column(open.len() as u64)?.into_iter().zip(&open) {
                        lists[i].push(item);
                    }
                    open.retain(|&i| lengths[i] > position);
                    position += 1;
                }
            }
            other => return Err(PackedJsonError::UnknownLayout(other)),
        }
        Ok(lists.into_iter().map(Json::Arr).collect())
    }

    fn objects(&mut self, count: usize) -> Result<Vec<Json>> {
        let mut rows: Vec<Object> = vec![Object::new(); count];
        // Grouped rows are stored in the order of their group value, rows with the same value keep their order.
        let mut stored: Vec<usize> = (0..count).collect();
        if self.byte()? == 1 {
            let key = self.string()?;
            self.text(self.strings[key].1 * count as u64)?;
            let mut groups = Vec::with_capacity(count);
            for (row, group) in rows.iter_mut().zip(self.column(count as u64)?) {
                let Json::Num(value) = group else {
                    return Err(PackedJsonError::GroupNotNumber);
                };
                obj_set(row, &self.strings[key].0, group);
                groups.push(value);
            }
            // Array.prototype.sort with (a, b) => a - b: NaN compares as equal
            stored.sort_by(|&a, &b| {
                (groups[a] - groups[b])
                    .partial_cmp(&0.0)
                    .unwrap_or(Ordering::Equal)
            });
        }
        let key_count = self.count()?;
        for _ in 0..key_count {
            let key = self.string()?;
            let present: Vec<usize> = if self.byte()? == 1 {
                let bitmap = self.bytes(count.div_ceil(8) as u64)?;
                stored
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| (bitmap[i >> 3] >> (i & 7)) & 1 == 1)
                    .map(|(_, &row)| row)
                    .collect()
            } else {
                stored.clone()
            };
            self.text(self.strings[key].1 * present.len() as u64)?;
            for (value, &row) in self.column(present.len() as u64)?.into_iter().zip(&present) {
                obj_set(&mut rows[row], &self.strings[key].0, value);
            }
        }
        Ok(rows.into_iter().map(Json::Obj).collect())
    }
}
