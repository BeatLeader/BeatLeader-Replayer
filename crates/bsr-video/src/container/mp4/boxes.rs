use super::box_types::FourCc;
use crate::bytes::get_array;

/// A box's type and bytes: `start..end` whole, its payload from `body`.
#[derive(Clone, Copy, Debug)]
pub(super) struct BoxRange {
    pub(super) kind: FourCc,
    pub(super) start: usize,
    pub(super) body: usize,
    pub(super) end: usize,
}

pub(super) fn be_u16(bytes: &[u8], at: usize) -> Option<u16> {
    get_array(bytes, at).map(u16::from_be_bytes)
}

pub(super) fn be_u32(bytes: &[u8], at: usize) -> Option<u32> {
    get_array(bytes, at).map(u32::from_be_bytes)
}

pub(super) fn be_u64(bytes: &[u8], at: usize) -> Option<u64> {
    get_array(bytes, at).map(u64::from_be_bytes)
}

/// A full box of version 1 (64-bit times and durations).
pub(super) fn is_version_1(bytes: &[u8], full_box: BoxRange) -> bool {
    bytes.get(full_box.body) == Some(&1)
}

/// A field that is 32-bit in a version 0 full box, 64-bit in version 1.
pub(super) fn versioned_u64(bytes: &[u8], version_1: bool, at: usize) -> Option<u64> {
    if version_1 {
        be_u64(bytes, at)
    } else {
        be_u32(bytes, at).map(u64::from)
    }
}

/// The header at `at`: the box's type, its length (None: up to its container's end) and its payload's start.
pub(super) fn header_at(bytes: &[u8], at: usize) -> Option<(FourCc, Option<u64>, usize)> {
    let size = be_u32(bytes, at)?;
    let kind = get_array(bytes, at + 4)?;
    match size {
        0 => Some((kind, None, at + 8)),
        1 => Some((kind, Some(be_u64(bytes, at + 8)?), at + 16)),
        size => Some((kind, Some(u64::from(size)), at + 8)),
    }
}

/// The boxes in `bytes[from..to]`; None when one runs past `to`.
pub(super) fn boxes(bytes: &[u8], from: usize, to: usize) -> Option<Vec<BoxRange>> {
    let mut out = Vec::new();
    let mut at = from;
    while at + 8 <= to {
        let (kind, length, body) = header_at(bytes, at)?;
        let length = length.unwrap_or((to - at) as u64);
        let end = at.checked_add(usize::try_from(length).ok()?)?;
        if length < 8 || end > to {
            return None;
        }
        out.push(BoxRange {
            kind,
            start: at,
            body,
            end,
        });
        at = end;
    }
    Some(out)
}

pub(super) fn find(list: &[BoxRange], kind: FourCc) -> Option<BoxRange> {
    list.iter().copied().find(|x| x.kind == kind)
}

pub(super) fn child(bytes: &[u8], parent: BoxRange, kind: FourCc) -> Option<BoxRange> {
    find(&boxes(bytes, parent.body, parent.end)?, kind)
}

/// The box at the end of `path`, each the child of the one before.
pub(super) fn descendant(bytes: &[u8], parent: BoxRange, path: &[FourCc]) -> Option<BoxRange> {
    path.iter()
        .try_fold(parent, |parent, kind| child(bytes, parent, *kind))
}

/// The timescale of a movie or media header.
pub(super) fn timescale(bytes: &[u8], header: BoxRange) -> Option<u32> {
    let version_1 = bytes.get(header.body)? == &1;
    // after the version / flags and the creation and modification times
    be_u32(bytes, header.body + if version_1 { 4 + 16 } else { 4 + 8 })
}
