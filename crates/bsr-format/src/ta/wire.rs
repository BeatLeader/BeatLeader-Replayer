//! The protobuf wire format of TA's messages: varints, 32- and 64-bit floats and length-delimited fields; packed
//! repeated scalars do not occur. Unknown fields are skipped, so a newer publisher can add fields. Tags and lengths
//! beyond 2^53 fail, as the page's decoder held them as JavaScript numbers.

use std::fmt;

const MAX_DEPTH: u32 = 64;
// Each two-byte empty message becomes a whole value; real packets and TARF records hold under 1 000.
const MAX_VALUES: u32 = 1 << 20;
/// JavaScript's Number.MAX_SAFE_INTEGER.
pub(crate) const MAX_SAFE: u64 = (1 << 53) - 1;

const VARINT: u8 = 0;
const FIXED64: u8 = 1;
const BLOCK: u8 = 2;
const FIXED32: u8 = 5;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WireError {
    Truncated,
    VarintOver64Bits,
    BeyondExactRange,
    UnsupportedWireType(u8),
    WrongWireType {
        message: &'static str,
        field: &'static str,
    },
    FieldZero,
    TooManyValues(&'static str),
    TooDeep,
    InvalidUtf8,
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WireError::Truncated => write!(f, "truncated protobuf data"),
            WireError::VarintOver64Bits => write!(f, "protobuf varint exceeds 64 bits"),
            WireError::BeyondExactRange => {
                write!(f, "protobuf integer exceeds exact browser range")
            }
            WireError::UnsupportedWireType(wire) => {
                write!(f, "unsupported protobuf wire type {wire}")
            }
            WireError::WrongWireType { message, field } => {
                write!(f, "wrong protobuf wire type for {message}.{field}")
            }
            WireError::FieldZero => write!(f, "invalid protobuf field zero"),
            WireError::TooManyValues(message) => {
                write!(f, "protobuf {message} has too many values")
            }
            WireError::TooDeep => write!(f, "protobuf nesting is too deep"),
            // TextDecoder's fatal error as Chrome and node word it
            WireError::InvalidUtf8 => {
                write!(f, "The encoded data was not valid for encoding utf-8")
            }
        }
    }
}

impl std::error::Error for WireError {}

pub(crate) struct Reader<'a> {
    bytes: &'a [u8],
    pub(crate) at: usize,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(bytes: &'a [u8]) -> Reader<'a> {
        Reader { bytes, at: 0 }
    }

    pub(crate) fn done(&self) -> bool {
        self.at >= self.bytes.len()
    }

    fn take(&mut self, n: u64) -> Result<&'a [u8], WireError> {
        let remaining = self.bytes.len() - self.at;
        let n = usize::try_from(n)
            .ok()
            .filter(|&n| n <= remaining)
            .ok_or(WireError::Truncated)?;
        let taken = &self.bytes[self.at..self.at + n];
        self.at += n;
        Ok(taken)
    }

    pub(crate) fn varint(&mut self) -> Result<u64, WireError> {
        let mut value = 0;
        for shift in (0..64).step_by(7) {
            let byte = self.take(1)?[0];
            if shift == 63 && byte > 1 {
                return Err(WireError::VarintOver64Bits);
            }
            value |= u64::from(byte & 127) << shift;
            if byte & 128 == 0 {
                break;
            }
        }
        Ok(value)
    }

    fn fixed<const N: usize>(&mut self) -> Result<[u8; N], WireError> {
        Ok(self.take(N as u64)?.try_into().unwrap())
    }

    fn block(&mut self) -> Result<&'a [u8], WireError> {
        let n = safe(self.varint()?)?;
        self.take(n)
    }

    fn skip(&mut self, wire: u8) -> Result<(), WireError> {
        match wire {
            VARINT => self.varint().map(drop),
            FIXED64 => self.take(8).map(drop),
            BLOCK => self.block().map(drop),
            FIXED32 => self.take(4).map(drop),
            other => Err(WireError::UnsupportedWireType(other)),
        }
    }
}

/// An integer the page held as a JavaScript number: exact up to 2^53.
pub(crate) fn safe(value: u64) -> Result<u64, WireError> {
    (value <= MAX_SAFE)
        .then_some(value)
        .ok_or(WireError::BeyondExactRange)
}

fn zigzag(value: u64) -> i64 {
    ((value >> 1) as i64) ^ -((value & 1) as i64)
}

pub(crate) fn signed(value: u64) -> Result<i64, WireError> {
    let v = zigzag(value);
    (v.unsigned_abs() <= MAX_SAFE)
        .then_some(v)
        .ok_or(WireError::BeyondExactRange)
}

pub(crate) trait Message: Default {
    const NAME: &'static str;

    fn field(&mut self, number: u32, f: Field<'_, '_>) -> Result<bool, WireError>;
}

pub(crate) struct Field<'r, 'a> {
    wire: u8,
    message: &'static str,
    reader: &'r mut Reader<'a>,
    values: &'r mut u32,
    depth: u32,
}

impl<'a> Field<'_, 'a> {
    fn expect(&mut self, wire: u8, name: &'static str, counted: bool) -> Result<(), WireError> {
        if self.wire != wire {
            return Err(WireError::WrongWireType {
                message: self.message,
                field: name,
            });
        }
        if counted {
            *self.values += 1;
            if *self.values > MAX_VALUES {
                return Err(WireError::TooManyValues(self.message));
            }
        }
        Ok(())
    }

    fn raw(mut self, name: &'static str, repeated: bool) -> Result<u64, WireError> {
        self.expect(VARINT, name, repeated)?;
        self.reader.varint()
    }

    pub(crate) fn string(
        mut self,
        name: &'static str,
        repeated: bool,
    ) -> Result<String, WireError> {
        self.expect(BLOCK, name, repeated)?;
        let text = std::str::from_utf8(self.reader.block()?).map_err(|_| WireError::InvalidUtf8)?;
        // TextDecoder drops a leading byte order mark
        Ok(text.strip_prefix('\u{feff}').unwrap_or(text).to_owned())
    }

    pub(crate) fn bytes(
        mut self,
        name: &'static str,
        repeated: bool,
    ) -> Result<Vec<u8>, WireError> {
        self.expect(BLOCK, name, repeated)?;
        Ok(self.reader.block()?.to_vec())
    }

    pub(crate) fn bool(self, name: &'static str, repeated: bool) -> Result<bool, WireError> {
        Ok(self.raw(name, repeated)? != 0)
    }

    pub(crate) fn float(mut self, name: &'static str, repeated: bool) -> Result<f32, WireError> {
        self.expect(FIXED32, name, repeated)?;
        Ok(f32::from_le_bytes(self.reader.fixed()?))
    }

    pub(crate) fn double(mut self, name: &'static str, repeated: bool) -> Result<f64, WireError> {
        self.expect(FIXED64, name, repeated)?;
        Ok(f64::from_le_bytes(self.reader.fixed()?))
    }

    /// int32 and enums: the low 32 bits.
    pub(crate) fn int32(self, name: &'static str, repeated: bool) -> Result<i32, WireError> {
        Ok(self.raw(name, repeated)? as i32)
    }

    pub(crate) fn uint32(self, name: &'static str, repeated: bool) -> Result<u32, WireError> {
        Ok(self.raw(name, repeated)? as u32)
    }

    pub(crate) fn int64(self, name: &'static str, repeated: bool) -> Result<i64, WireError> {
        Ok(self.raw(name, repeated)? as i64)
    }

    pub(crate) fn uint64(self, name: &'static str, repeated: bool) -> Result<u64, WireError> {
        self.raw(name, repeated)
    }

    pub(crate) fn sint64(self, name: &'static str, repeated: bool) -> Result<i64, WireError> {
        Ok(zigzag(self.raw(name, repeated)?))
    }

    pub(crate) fn message<T: Message>(
        mut self,
        name: &'static str,
        _repeated: bool,
    ) -> Result<T, WireError> {
        self.expect(BLOCK, name, true)?;
        let bytes = self.reader.block()?;
        let mut out = T::default();
        read(bytes, self.depth + 1, self.values, &mut out)?;
        Ok(out)
    }

    /// An entry of a `map<string, string>`: a message with the key in field 1 and the value in field 2.
    pub(crate) fn string_entry(self, name: &'static str) -> Result<(String, String), WireError> {
        let entry: StringEntry = self.message(name, true)?;
        Ok((entry.key, entry.value))
    }
}

#[derive(Default)]
struct StringEntry {
    key: String,
    value: String,
}

impl Message for StringEntry {
    const NAME: &'static str = "MapEntry";

    fn field(&mut self, number: u32, f: Field<'_, '_>) -> Result<bool, WireError> {
        match number {
            1 => self.key = f.string("key", false)?,
            2 => self.value = f.string("value", false)?,
            _ => return Ok(false),
        }
        Ok(true)
    }
}

/// [`Message`] for one reading loop of all messages (a loop per message type made the browser's module larger).
trait Fields {
    fn name(&self) -> &'static str;

    fn read_field(&mut self, number: u32, f: Field<'_, '_>) -> Result<bool, WireError>;
}

impl<T: Message> Fields for T {
    fn name(&self) -> &'static str {
        T::NAME
    }

    fn read_field(&mut self, number: u32, f: Field<'_, '_>) -> Result<bool, WireError> {
        self.field(number, f)
    }
}

pub(crate) fn decode<T: Message>(bytes: &[u8]) -> Result<T, WireError> {
    let mut out = T::default();
    read(bytes, 0, &mut 0, &mut out)?;
    Ok(out)
}

fn read(bytes: &[u8], depth: u32, values: &mut u32, out: &mut dyn Fields) -> Result<(), WireError> {
    if depth > MAX_DEPTH {
        return Err(WireError::TooDeep);
    }
    let mut reader = Reader::new(bytes);
    while !reader.done() {
        let tag = safe(reader.varint()?)?;
        // the page read the field number with `tag >>> 3`: of the tag's low 32 bits
        let number = ((tag & 0xffff_ffff) >> 3) as u32;
        let wire = (tag & 7) as u8;
        if number == 0 {
            return Err(WireError::FieldZero);
        }
        let field = Field {
            wire,
            message: out.name(),
            reader: &mut reader,
            values,
            depth,
        };
        if !out.read_field(number, field)? {
            reader.skip(wire)?;
        }
    }
    Ok(())
}
