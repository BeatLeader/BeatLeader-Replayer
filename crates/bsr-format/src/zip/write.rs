use super::{
    crc32_update, CENTRAL_HEADER_SIG, END_OF_CENTRAL_SIG, LOCAL_HEADER_SIG, METHOD_STORED,
};

const FLAG_UTF8: u16 = 1 << 11;
const DATE_1980_01_01: u16 = (1 << 5) | 1;

/// An archive of stored entries with UTF-8 names, dated 1980-01-01.
pub fn stored_zip<'a>(entries: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    let mut count = 0u16;
    for (name, data) in entries {
        let crc = crc32_update(0, data);
        let offset = out.len() as u32;
        let size = data.len() as u32;
        let common = |header: &mut Vec<u8>| {
            for value in [20u16, FLAG_UTF8, METHOD_STORED, 0, DATE_1980_01_01] {
                header.extend_from_slice(&value.to_le_bytes());
            }
            for value in [crc, size, size] {
                header.extend_from_slice(&value.to_le_bytes());
            }
            header.extend_from_slice(&(name.len() as u16).to_le_bytes());
            header.extend_from_slice(&0u16.to_le_bytes());
        };
        out.extend_from_slice(&LOCAL_HEADER_SIG.to_le_bytes());
        common(&mut out);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        central.extend_from_slice(&CENTRAL_HEADER_SIG.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        common(&mut central);
        for value in [0u16, 0, 0] {
            central.extend_from_slice(&value.to_le_bytes());
        }
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
        count += 1;
    }
    let central_at = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&END_OF_CENTRAL_SIG.to_le_bytes());
    for value in [0u16, 0, count, count] {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&central_at.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}
