use crate::{MAGIC, VERSION};
use serde::Serialize;

/// Sections are appended in order, aligned to 16 bytes.
#[derive(Default)]
pub struct Writer {
    sections: Vec<([u8; 4], Vec<u8>)>,
}

impl Writer {
    pub fn raw(&mut self, tag: [u8; 4], bytes: Vec<u8>) {
        self.sections.push((tag, bytes));
    }

    pub fn json<T: Serialize>(&mut self, tag: [u8; 4], value: &T) {
        self.sections
            .push((tag, serde_json::to_vec(value).expect("pack json")));
    }

    pub fn finish(self) -> Vec<u8> {
        let header = 16 + self.sections.len() * 24;
        let align = |v: usize| (v + 15) & !15;
        let mut out = Vec::new();
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&(self.sections.len() as u32).to_le_bytes());
        let mut offset = align(header);
        let mut table = Vec::new();
        for (tag, bytes) in &self.sections {
            table.extend_from_slice(tag);
            table.extend_from_slice(&0u32.to_le_bytes());
            table.extend_from_slice(&(offset as u64).to_le_bytes());
            table.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
            offset = align(offset + bytes.len());
        }
        out.extend_from_slice(&table);
        for (_, bytes) in &self.sections {
            out.resize(align(out.len()), 0);
            out.extend_from_slice(bytes);
        }
        out
    }
}
