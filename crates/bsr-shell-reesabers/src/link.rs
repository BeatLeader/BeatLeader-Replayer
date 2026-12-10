use std::str::FromStr;

use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig, URL_SAFE_NO_PAD};
use base64::engine::DecodePaddingMode;
use base64::{alphabet, Engine};
use bsr_shell_core::json::{self, Json};
use bsr_shell_core::number::{js_string_to_number, js_trim};

use crate::setup::{setup_from_presets, Group, Setup, VERSION};
use crate::tables::LISTS;
use crate::values::{is_id, is_object};

pub const UNREADABLE_LINK: &str = "The link's ReeSabers setup couldn't be read.";

const ATOB: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new()
        .with_decode_padding_mode(DecodePaddingMode::RequireNone)
        .with_decode_allow_trailing_bits(true),
);

/// atob's forgiving-base64 decode.
fn atob(text: &str) -> Option<Vec<u8>> {
    let mut data: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if data.len().is_multiple_of(4) {
        if data.ends_with(b"==") {
            data.truncate(data.len() - 2);
        } else if data.ends_with(b"=") {
            data.truncate(data.len() - 1);
        }
    }
    if data.len() % 4 == 1 {
        return None;
    }
    ATOB.decode(data).ok()
}

/// The setup as a `?reesetup=` value; its local presets stay out (they name files on this device).
pub fn encode_setup(setup: &Setup) -> String {
    let setup = setup.without_local();
    let equipped = LISTS
        .iter()
        .zip(setup.lists.iter())
        .filter(|(_, groups)| !groups.is_empty())
        .map(|(list, groups)| {
            let groups = groups.iter().map(Group::compact).collect();
            (list.key.to_owned(), Json::Arr(groups))
        })
        .collect();
    let mut document = vec![
        ("version".into(), Json::Num(VERSION)),
        ("equipped".into(), Json::Obj(equipped)),
    ];
    if let Some(preferences) = setup.preferences.as_ref().and_then(|p| p.compact()) {
        document.push(("preferences".into(), preferences));
    }
    URL_SAFE_NO_PAD.encode(Json::Obj(document).stringify())
}

pub fn decode_setup(text: &str) -> Option<Setup> {
    if !text.is_ascii() {
        return None;
    }
    let standard = text.replace('-', "+").replace('_', "/");
    let padded = format!("{standard}{}", "=".repeat((4 - standard.len() % 4) % 4));
    let bytes = atob(&padded)?;
    // TextDecoder drops a byte order mark.
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let document = json::parse(&String::from_utf8_lossy(bytes)).ok()?;
    let is_setup = is_object(&document)
        && document.get("version") == Some(&Json::Num(VERSION))
        && document.get("equipped").is_some_and(is_object);
    is_setup.then(|| Setup::normalize(Some(&document)).without_local())
}

#[derive(Clone, Debug, PartialEq)]
pub struct PresetEntry {
    pub preset_id: f64,
    pub file_id: Option<f64>,
}

pub fn parse_reesaber_param(text: Option<&str>) -> Vec<PresetEntry> {
    let is_digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    text.unwrap_or("")
        .split(',')
        .map(js_trim)
        .filter_map(|entry| {
            let (preset, file) = entry
                .split_once('.')
                .map_or((entry, None), |(preset, file)| (preset, Some(file)));
            (is_digits(preset) && file.is_none_or(is_digits)).then(|| PresetEntry {
                preset_id: js_string_to_number(preset),
                file_id: file.map(js_string_to_number),
            })
        })
        .filter(|entry| is_id(entry.preset_id) && entry.file_id.is_none_or(is_id))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Player,
    Mine,
    None,
}

pub const SOURCES: [(Source, &str); 3] = [
    (Source::Player, "Player's"),
    (Source::Mine, "Mine"),
    (Source::None, "None"),
];

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::Player => "player",
            Source::Mine => "mine",
            Source::None => "none",
        }
    }
}

impl FromStr for Source {
    type Err = ();

    fn from_str(text: &str) -> Result<Source, ()> {
        SOURCES
            .iter()
            .map(|(source, _)| *source)
            .find(|source| source.as_str() == text)
            .ok_or(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reesetup {
    Source(Source),
    Setup(Setup),
    Unreadable,
}

pub fn parse_reesetup_param(text: Option<&str>) -> Option<Reesetup> {
    let text = js_trim(text.unwrap_or(""));
    if text.is_empty() {
        return None;
    }
    if let Ok(source) = text.parse() {
        return Some(Reesetup::Source(source));
    }
    Some(decode_setup(text).map_or(Reesetup::Unreadable, Reesetup::Setup))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    Setup {
        setup: Setup,
        text: String,
    },
    Pending {
        entries: Vec<PresetEntry>,
        text: String,
    },
    Source {
        source: Source,
        text: String,
    },
}

impl Link {
    pub fn read(
        reesetup: Option<&str>,
        reesaber: Option<&str>,
    ) -> (Option<Link>, Option<&'static str>) {
        let setup = parse_reesetup_param(reesetup);
        let error = matches!(setup, Some(Reesetup::Unreadable)).then_some(UNREADABLE_LINK);
        if let Some(Reesetup::Setup(setup)) = setup {
            let link = Link::Setup {
                setup,
                text: "a shared setup".into(),
            };
            return (Some(link), error);
        }
        let entries = parse_reesaber_param(reesaber);
        if !entries.is_empty() {
            let text = format!("?reesaber={}", reesaber.unwrap_or(""));
            return (Some(Link::Pending { entries, text }), error);
        }
        match setup {
            Some(Reesetup::Source(source)) => {
                let text = format!("?reesetup={}", source.as_str());
                (Some(Link::Source { source, text }), error)
            }
            _ => (None, error),
        }
    }

    pub fn text(&self) -> &str {
        match self {
            Link::Setup { text, .. } | Link::Pending { text, .. } | Link::Source { text, .. } => {
                text
            }
        }
    }

    pub fn resolve(&mut self, records: &[(f64, Json)]) -> Option<String> {
        let Link::Pending { entries, text } = self else {
            return None;
        };
        let setup = setup_from_presets(entries, records);
        let error = setup
            .is_empty()
            .then(|| format!("{text}: no preset file to draw"));
        *self = Link::Setup {
            setup,
            text: std::mem::take(text),
        };
        error
    }
}
