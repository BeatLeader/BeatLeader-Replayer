use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use percent_encoding::{percent_decode_str, percent_encode, AsciiSet, NON_ALPHANUMERIC};

/// Unreserved characters and '/' stay as they are.
const PATH: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~')
    .remove(b'/');

/// Percent-decoded; None for other schemes.
pub(super) fn uri_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let rest = if rest.starts_with('/') {
        rest
    } else {
        &rest[rest.find('/')?..]
    };
    let bytes = percent_decode_str(rest).collect();
    Some(PathBuf::from(OsString::from_vec(bytes)))
}

pub(super) fn file_uri(path: &Path) -> String {
    format!(
        "file://{}",
        percent_encode(path.as_os_str().as_bytes(), PATH)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uris_both_ways() {
        let p = Path::new("/home/a b/Beat Saber_Data/CustomLevels/1a2 (Song – x)/Info.dat");
        let u = file_uri(p);
        assert!(u.starts_with("file:///home/a%20b/"));
        assert_eq!(uri_path(&u).as_deref(), Some(p));
        assert_eq!(
            uri_path("file://localhost/tmp/x%2Fy").as_deref(),
            Some(Path::new("/tmp/x/y"))
        );
        assert_eq!(uri_path("https://x/y"), None);
        assert_eq!(
            uri_path("file:///tmp/100%").as_deref(),
            Some(Path::new("/tmp/100%"))
        );
    }
}
