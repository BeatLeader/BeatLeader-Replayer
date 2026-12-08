use crate::{Error, Result};

pub struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Reader<'a> {
        Reader { data, pos: 0 }
    }

    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        if self.remaining() < n {
            return Err(Error("truncated"));
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.take(N)?.try_into().unwrap())
    }
}

/// Little-endian numbers, u32-counted lists and strings, a u8 flag before an option.
pub trait Wire<'a>: Sized {
    fn put(&self, out: &mut Vec<u8>);
    fn get(r: &mut Reader<'a>) -> Result<Self>;
}

macro_rules! wire_num {
    ($($t:ty),*) => {$(
        impl<'a> Wire<'a> for $t {
            fn put(&self, out: &mut Vec<u8>) {
                out.extend_from_slice(&self.to_le_bytes());
            }
            fn get(r: &mut Reader<'a>) -> Result<Self> {
                Ok(<$t>::from_le_bytes(r.array()?))
            }
        }
    )*};
}
wire_num!(u8, u16, u32, u64, i32, f32, f64);

impl<'a> Wire<'a> for bool {
    fn put(&self, out: &mut Vec<u8>) {
        out.push(*self as u8);
    }
    fn get(r: &mut Reader<'a>) -> Result<Self> {
        match u8::get(r)? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Error("bad bool")),
        }
    }
}

impl<'a> Wire<'a> for &'a [u8] {
    fn put(&self, out: &mut Vec<u8>) {
        (self.len() as u32).put(out);
        out.extend_from_slice(self);
    }
    fn get(r: &mut Reader<'a>) -> Result<Self> {
        let n = u32::get(r)? as usize;
        r.take(n)
    }
}

impl<'a> Wire<'a> for &'a str {
    fn put(&self, out: &mut Vec<u8>) {
        self.as_bytes().put(out);
    }
    fn get(r: &mut Reader<'a>) -> Result<Self> {
        std::str::from_utf8(<&[u8]>::get(r)?).map_err(|_| Error("bad utf-8"))
    }
}

impl<'a, T: Wire<'a>> Wire<'a> for Option<T> {
    fn put(&self, out: &mut Vec<u8>) {
        match self {
            None => out.push(0),
            Some(v) => {
                out.push(1);
                v.put(out);
            }
        }
    }
    fn get(r: &mut Reader<'a>) -> Result<Self> {
        match u8::get(r)? {
            0 => Ok(None),
            1 => Ok(Some(T::get(r)?)),
            _ => Err(Error("bad option")),
        }
    }
}

impl<'a, T: Wire<'a>> Wire<'a> for Vec<T> {
    fn put(&self, out: &mut Vec<u8>) {
        (self.len() as u32).put(out);
        for v in self {
            v.put(out);
        }
    }
    fn get(r: &mut Reader<'a>) -> Result<Self> {
        let n = u32::get(r)? as usize;
        // every element takes a byte: a corrupt count can't reserve past the input
        if n > r.remaining() {
            return Err(Error("bad count"));
        }
        (0..n).map(|_| T::get(r)).collect()
    }
}

impl<'a, T: Wire<'a>, const N: usize> Wire<'a> for [T; N] {
    fn put(&self, out: &mut Vec<u8>) {
        for v in self {
            v.put(out);
        }
    }
    fn get(r: &mut Reader<'a>) -> Result<Self> {
        let v = (0..N).map(|_| T::get(r)).collect::<Result<Vec<T>>>()?;
        v.try_into().map_err(|_| Error("array"))
    }
}

macro_rules! wire_struct {
    ($name:ident { $($field:ident),* $(,)? }) => {
        impl<'a> Wire<'a> for $name {
            fn put(&self, out: &mut Vec<u8>) {
                $(self.$field.put(out);)*
            }
            fn get(r: &mut Reader<'a>) -> Result<Self> {
                Ok($name { $($field: Wire::get(r)?),* })
            }
        }
    };
    ($name:ident<'a> { $($field:ident),* $(,)? }) => {
        impl<'a> Wire<'a> for $name<'a> {
            fn put(&self, out: &mut Vec<u8>) {
                $(self.$field.put(out);)*
            }
            fn get(r: &mut Reader<'a>) -> Result<Self> {
                Ok($name { $($field: Wire::get(r)?),* })
            }
        }
    };
}

macro_rules! wire_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $variant:ident = $value:literal),* $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr(u8)]
        pub enum $name {
            $($(#[$vm])* $variant = $value),*
        }
        impl<'a> Wire<'a> for $name {
            fn put(&self, out: &mut Vec<u8>) {
                out.push(*self as u8);
            }
            fn get(r: &mut Reader<'a>) -> Result<Self> {
                match u8::get(r)? {
                    $($value => Ok($name::$variant),)*
                    _ => Err(Error(concat!("bad ", stringify!($name)))),
                }
            }
        }
    };
}
