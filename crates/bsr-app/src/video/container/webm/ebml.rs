use super::element_ids::TOP_LEVEL;

/// An element: its ID and its payload's range (an unknown size: up to where its parent ends).
#[derive(Clone, Copy, Debug)]
pub(super) struct Element {
    pub(super) id: u32,
    pub(super) body: usize,
    pub(super) end: usize,
    pub(super) unknown_size: bool,
}

/// The element ID at `at` (its length marker kept, as IDs are written) and its length.
fn id_at(bytes: &[u8], at: usize) -> Option<(u32, usize)> {
    let first = *bytes.get(at)?;
    let length = first.leading_zeros() as usize + 1;
    if length > 4 {
        return None;
    }
    let mut id = 0u32;
    for k in 0..length {
        id = (id << 8) | u32::from(*bytes.get(at + k)?);
    }
    Some((id, length))
}

/// The variable-length integer at `at` (None: all ones, an unknown size) and its length.
pub(super) fn size_at(bytes: &[u8], at: usize) -> Option<(Option<u64>, usize)> {
    let first = *bytes.get(at)?;
    let length = first.leading_zeros() as usize + 1;
    if length > 8 {
        return None;
    }
    let mut value = u64::from(first) & (0xff >> length);
    let mut all_ones = value == (0xff >> length);
    for k in 1..length {
        let byte = *bytes.get(at + k)?;
        all_ones &= byte == 0xff;
        value = (value << 8) | u64::from(byte);
    }
    Some((if all_ones { None } else { Some(value) }, length))
}

fn element_at(bytes: &[u8], at: usize, to: usize) -> Option<Element> {
    let (id, id_length) = id_at(bytes, at)?;
    let (size, size_length) = size_at(bytes, at + id_length)?;
    let body = at + id_length + size_length;
    let end = match size {
        Some(size) => body.checked_add(usize::try_from(size).ok()?)?,
        None => to,
    };
    if end > to || body > to {
        return None;
    }
    Some(Element {
        id,
        body,
        end,
        unknown_size: size.is_none(),
    })
}

pub(super) fn uint(bytes: &[u8], element: Element) -> u64 {
    bytes[element.body..element.end]
        .iter()
        .take(8)
        .fold(0u64, |value, byte| (value << 8) | u64::from(*byte))
}

pub(super) fn float(bytes: &[u8], element: Element) -> f64 {
    let payload = &bytes[element.body..element.end];
    match payload.len() {
        4 => f64::from(f32::from_be_bytes(payload.try_into().unwrap_or([0; 4]))),
        8 => f64::from_be_bytes(payload.try_into().unwrap_or([0; 8])),
        _ => 0.0,
    }
}

/// The children in `bytes[from..to]`; a file cut short ends at its last whole element.
pub(super) fn children(bytes: &[u8], from: usize, to: usize) -> Result<Vec<Element>, String> {
    let mut out = Vec::new();
    let mut at = from;
    while at < to {
        let Some(mut element) = element_at(bytes, at, to) else {
            break;
        };
        if element.unknown_size {
            element.end = next_top_level(bytes, element.body, to);
        }
        out.push(element);
        if element.end <= at {
            return Err(format!("a broken element at {at}"));
        }
        at = element.end;
    }
    Ok(out)
}

/// Where an unknown-sized element ends: the next top-level element inside it, else `to`.
fn next_top_level(bytes: &[u8], from: usize, to: usize) -> usize {
    let mut at = from;
    while at < to {
        let Some(element) = element_at(bytes, at, to) else {
            return to;
        };
        if TOP_LEVEL.contains(&element.id) {
            return at;
        }
        // a child of unknown size: its own content runs to the same end
        at = if element.unknown_size {
            element.body
        } else {
            element.end
        };
    }
    to
}
