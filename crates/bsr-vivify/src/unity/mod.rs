mod asset_bundle;
pub mod bundle;
pub mod class;
pub mod lzma;
pub mod reader;
pub mod serialized;
pub mod value;

pub use asset_bundle::{keep_drawable, keep_serialized, AssetBundle, ObjRef};
pub use value::Value;

#[derive(Debug)]
pub enum Error {
    Eof,
    Format(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::Eof => write!(f, "unexpected end of data"),
            Error::Format(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for Error {}
