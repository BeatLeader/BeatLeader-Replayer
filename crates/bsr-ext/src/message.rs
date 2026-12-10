use crate::wire::{Reader, Wire};
use crate::{Error, Result};
use crate::{FrameInput, GroupSettings, Preferences, Slot};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blob<'a> {
    pub key: &'a str,
    pub data: &'a [u8],
}
wire_struct!(Blob<'a> { key, data });

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReplayInfo<'a> {
    /// The replay's custom data entries.
    pub blobs: Vec<Blob<'a>>,
    /// (song time s, bpm) where each tempo starts; empty when unknown.
    pub bpm: Vec<[f32; 2]>,
    pub note_jump_duration: f32,
    pub song_duration: f32,
    /// Not bombs, not fakes; 0 without notes.
    pub last_note_time: f32,
    /// BeatLeader's ("DA,GN"); DA and GN leave the color notes unhosted.
    pub modifiers: &'a str,
    /// Saber colors A and B, gamma (NoteColorsLookAlike).
    pub scheme: [[f32; 4]; 2],
    /// No HMD (the pcref harness): groups take `in_fpfc`, else `in_vr`.
    pub fpfc: bool,
}
wire_struct!(ReplayInfo<'a> { blobs, bpm, note_jump_duration, song_duration, last_note_time, modifiers, scheme, fpfc });

#[derive(Clone, Debug, PartialEq)]
pub enum Message<'a> {
    /// Answered with [`crate::Command::Version`].
    Hello {
        version: u32,
    },
    /// A `.reesaber` zip or JSON preset, sent once however many slots equip it.
    Asset {
        key: u32,
        name: &'a str,
        data: &'a [u8],
    },
    DropAsset {
        key: u32,
    },
    Replay(ReplayInfo<'a>),
    Frame(FrameInput),
    /// The slot's group (re)placed with the asset's preset.
    Equip {
        slot: Slot,
        asset: u32,
        settings: GroupSettings,
    },
    /// The slot's group keeps its preset.
    Settings {
        slot: Slot,
        settings: GroupSettings,
    },
    /// The list's later groups keep their slots.
    Unequip {
        slot: Slot,
    },
    /// Replaces the player's preferences (the default until one comes).
    Preferences(Preferences),
}

impl<'a> Message<'a> {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        match self {
            Message::Hello { version } => {
                0u32.put(&mut out);
                version.put(&mut out);
            }
            Message::Asset { key, name, data } => {
                1u32.put(&mut out);
                key.put(&mut out);
                name.put(&mut out);
                data.put(&mut out);
            }
            Message::DropAsset { key } => {
                2u32.put(&mut out);
                key.put(&mut out);
            }
            Message::Replay(r) => {
                3u32.put(&mut out);
                r.put(&mut out);
            }
            Message::Frame(f) => {
                4u32.put(&mut out);
                f.put(&mut out);
            }
            Message::Equip {
                slot,
                asset,
                settings,
            } => {
                5u32.put(&mut out);
                slot.put(&mut out);
                asset.put(&mut out);
                settings.put(&mut out);
            }
            Message::Settings { slot, settings } => {
                6u32.put(&mut out);
                slot.put(&mut out);
                settings.put(&mut out);
            }
            Message::Unequip { slot } => {
                7u32.put(&mut out);
                slot.put(&mut out);
            }
            Message::Preferences(p) => {
                8u32.put(&mut out);
                p.put(&mut out);
            }
        }
        out
    }

    pub fn decode(bytes: &'a [u8]) -> Result<Message<'a>> {
        let mut r = Reader::new(bytes);
        let m = match u32::get(&mut r)? {
            0 => Message::Hello {
                version: Wire::get(&mut r)?,
            },
            1 => Message::Asset {
                key: Wire::get(&mut r)?,
                name: Wire::get(&mut r)?,
                data: Wire::get(&mut r)?,
            },
            2 => Message::DropAsset {
                key: Wire::get(&mut r)?,
            },
            3 => Message::Replay(Wire::get(&mut r)?),
            4 => Message::Frame(Wire::get(&mut r)?),
            5 => Message::Equip {
                slot: Wire::get(&mut r)?,
                asset: Wire::get(&mut r)?,
                settings: Wire::get(&mut r)?,
            },
            6 => Message::Settings {
                slot: Wire::get(&mut r)?,
                settings: Wire::get(&mut r)?,
            },
            7 => Message::Unequip {
                slot: Wire::get(&mut r)?,
            },
            8 => Message::Preferences(Wire::get(&mut r)?),
            _ => return Err(Error("unknown message")),
        };
        if r.remaining() != 0 {
            return Err(Error("trailing message bytes"));
        }
        Ok(m)
    }
}
