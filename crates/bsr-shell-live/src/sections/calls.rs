//! A walk's sections as the player's calls: runs of frames and of each event kind between an info and an end merged.

use super::{ReplayInfo, Section, SectionData, SectionType};

#[derive(Clone, Debug, PartialEq)]
pub enum PlayerCall {
    /// The info struct.
    Info { bytes: Vec<u8>, info: ReplayInfo },
    /// 92-byte records.
    Frames {
        bytes: Vec<u8>,
        count: u32,
        last_time: f32,
    },
    /// One section of the kind: its type, the summed count, the records.
    Events {
        kind: SectionType,
        bytes: Vec<u8>,
        count: u32,
    },
    /// The info struct of the end section.
    End {
        bytes: Vec<u8>,
        info: ReplayInfo,
        end_type: i32,
        fail_time: f32,
        should_upload: bool,
    },
}

/// The runs merged since the last info or end.
#[derive(Default)]
struct Batch {
    frames: Vec<u8>,
    frame_count: u32,
    last_time: f32,
    /// By type byte: the summed count and the records.
    events: std::collections::BTreeMap<u8, (u32, Vec<u8>)>,
}

impl Batch {
    fn flush(&mut self, calls: &mut Vec<PlayerCall>) {
        if self.frame_count > 0 {
            calls.push(PlayerCall::Frames {
                bytes: std::mem::take(&mut self.frames),
                count: self.frame_count,
                last_time: self.last_time,
            });
        }
        self.frame_count = 0;
        for (kind, (count, records)) in std::mem::take(&mut self.events) {
            let mut section = Vec::with_capacity(5 + records.len());
            section.push(kind);
            section.extend_from_slice(&count.to_le_bytes());
            section.extend_from_slice(&records);
            calls.push(PlayerCall::Events {
                kind: SectionType::from_byte(kind).unwrap(),
                bytes: section,
                count,
            });
        }
    }
}

/// The player's calls for a walk's sections, in order. Runs of frames and of each event kind between an info and an
/// end are merged (a replay keeps the lists apart: only the order within a kind matters).
pub fn player_calls(bytes: &[u8], sections: &[Section]) -> Vec<PlayerCall> {
    let mut calls = Vec::new();
    let mut batch = Batch::default();
    for section in sections {
        match &section.data {
            SectionData::Info(info) => {
                batch.flush(&mut calls);
                calls.push(PlayerCall::Info {
                    bytes: bytes[section.body()..section.end].to_vec(),
                    info: info.clone(),
                });
            }
            SectionData::End {
                info,
                info_end,
                end_type,
                fail_time,
                should_upload,
            } => {
                batch.flush(&mut calls);
                calls.push(PlayerCall::End {
                    bytes: bytes[section.body()..*info_end].to_vec(),
                    info: info.clone(),
                    end_type: *end_type,
                    fail_time: *fail_time,
                    should_upload: *should_upload,
                });
            }
            SectionData::Frames {
                count,
                records,
                times,
            } if section.kind == SectionType::Frames && *count > 0 => {
                batch
                    .frames
                    .extend_from_slice(&bytes[*records..section.end]);
                batch.frame_count += count;
                if let Some((_, last)) = times {
                    batch.last_time = *last;
                }
            }
            SectionData::Events { count, records } if *count > 0 => {
                let run = batch.events.entry(section.kind.byte()).or_default();
                run.0 += count;
                run.1.extend_from_slice(&bytes[*records..section.end]);
            }
            _ => {}
        }
    }
    batch.flush(&mut calls);
    calls
}
