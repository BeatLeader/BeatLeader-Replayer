use super::box_types::{FourCc, MEDIA_HEADER, MOVIE_HEADER, TRACK_HEADER};
use super::boxes::{boxes, BoxRange};

pub(super) fn put_box(out: &mut Vec<u8>, kind: FourCc, body: &[u8]) {
    out.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
    out.extend_from_slice(&kind);
    out.extend_from_slice(body);
}

pub(super) fn full_box_body(version: u8, flags: u32, fields: &[u8]) -> Vec<u8> {
    let mut body = vec![
        version,
        (flags >> 16) as u8,
        (flags >> 8) as u8,
        flags as u8,
    ];
    body.extend_from_slice(fields);
    body
}

/// An entry count, then each entry's fields.
pub(super) fn counted_entries<const N: usize>(entries: &[[u32; N]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + entries.len() * N * 4);
    out.extend_from_slice(&(entries.len() as u32).to_be_bytes());
    for entry in entries {
        for field in entry {
            out.extend_from_slice(&field.to_be_bytes());
        }
    }
    out
}

pub(super) enum Rewrite {
    Keep,
    Drop,
    Replace(Vec<u8>),
}

impl Rewrite {
    /// A container rebuilt, or kept as it is when its children cannot be read.
    pub(super) fn rebuilt(rebuilt: Option<Vec<u8>>) -> Rewrite {
        rebuilt.map_or(Rewrite::Keep, Rewrite::Replace)
    }
}

/// A copy of container box `container` with each child kept, dropped or replaced by `rewrite`; None when its children
/// cannot be read.
pub(super) fn rebuild(
    bytes: &[u8],
    container: BoxRange,
    rewrite: &mut dyn FnMut(BoxRange) -> Rewrite,
) -> Option<Vec<u8>> {
    let mut body = Vec::new();
    for child in boxes(bytes, container.body, container.end)? {
        match rewrite(child) {
            Rewrite::Keep => body.extend_from_slice(&bytes[child.start..child.end]),
            Rewrite::Drop => {}
            Rewrite::Replace(new) => body.extend_from_slice(&new),
        }
    }
    let mut out = Vec::new();
    put_box(&mut out, container.kind, &body);
    Some(out)
}

/// A movie, track or media header with its duration set.
pub(super) fn with_duration(bytes: &[u8], header: BoxRange, duration: u64) -> Vec<u8> {
    let mut body = bytes[header.body..header.end].to_vec();
    let version_1 = body.first() == Some(&1);
    // after the version / flags, the creation and modification times, and the timescale (a track header: the track ID
    // and a reserved word)
    let duration_at = match (header.kind, version_1) {
        (MOVIE_HEADER | MEDIA_HEADER, false) => Some(4 + 4 + 4 + 4),
        (MOVIE_HEADER | MEDIA_HEADER, true) => Some(4 + 8 + 8 + 4),
        (TRACK_HEADER, false) => Some(4 + 4 + 4 + 4 + 4),
        (TRACK_HEADER, true) => Some(4 + 8 + 8 + 4 + 4),
        _ => None,
    };
    if let Some(at) = duration_at {
        if version_1 && at + 8 <= body.len() {
            body[at..at + 8].copy_from_slice(&duration.to_be_bytes());
        } else if !version_1 && at + 4 <= body.len() {
            body[at..at + 4].copy_from_slice(&(duration.min(u32::MAX as u64) as u32).to_be_bytes());
        }
    }
    let mut out = Vec::new();
    put_box(&mut out, header.kind, &body);
    out
}
