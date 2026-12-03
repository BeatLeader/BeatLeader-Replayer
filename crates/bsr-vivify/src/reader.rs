//! Byte cursor with Unity's conventions: big-endian bundle headers, little-endian object data, 4-byte alignment
//! after flagged fields, null-terminated and length-prefixed strings.

use crate::Error;

pub struct Reader<'a> {
    pub data: &'a [u8],
    pub pos: usize,
    pub big_endian: bool,
}

macro_rules! read_num {
    ($name:ident, $t:ty, $n:expr) => {
        pub fn $name(&mut self) -> Result<$t, Error> {
            let b = self.bytes($n)?;
            let mut a = [0u8; $n];
            a.copy_from_slice(b);
            Ok(if self.big_endian { <$t>::from_be_bytes(a) } else { <$t>::from_le_bytes(a) })
        }
    };
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8], big_endian: bool) -> Self {
        Reader { data, pos: 0, big_endian }
    }

    pub fn at(data: &'a [u8], pos: usize, big_endian: bool) -> Self {
        Reader { data, pos, big_endian }
    }

    pub fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    pub fn bytes(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let end = self.pos.checked_add(n).ok_or(Error::Eof)?;
        if end > self.data.len() {
            return Err(Error::Eof);
        }
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }

    pub fn skip(&mut self, n: usize) -> Result<(), Error> {
        self.bytes(n).map(|_| ())
    }

    pub fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.bytes(1)?[0])
    }

    pub fn i8(&mut self) -> Result<i8, Error> {
        Ok(self.u8()? as i8)
    }

    pub fn bool(&mut self) -> Result<bool, Error> {
        Ok(self.u8()? != 0)
    }

    read_num!(u16, u16, 2);
    read_num!(i16, i16, 2);
    read_num!(u32, u32, 4);
    read_num!(i32, i32, 4);
    read_num!(u64, u64, 8);
    read_num!(i64, i64, 8);
    read_num!(f32, f32, 4);
    read_num!(f64, f64, 8);

    /// Aligns to `n` from the buffer's start: Unity aligns relative to the object, so callers pass the object's slice.
    pub fn align(&mut self, n: usize) {
        let r = self.pos % n;
        if r != 0 {
            self.pos = (self.pos + n - r).min(self.data.len().max(self.pos));
        }
    }

    pub fn cstr(&mut self) -> Result<String, Error> {
        let start = self.pos;
        let rest = &self.data[start.min(self.data.len())..];
        let len = rest.iter().position(|&b| b == 0).ok_or(Error::Eof)?;
        self.pos = start + len + 1;
        Ok(String::from_utf8_lossy(&rest[..len]).into_owned())
    }

    /// Unity's aligned string: i32 length, bytes, 4-byte alignment.
    pub fn aligned_string(&mut self) -> Result<String, Error> {
        let n = self.i32()?;
        if n < 0 {
            return Err(Error::Format(format!("negative string length {n}")));
        }
        let b = self.bytes(n as usize)?;
        let s = String::from_utf8_lossy(b).into_owned();
        self.align(4);
        Ok(s)
    }
}
