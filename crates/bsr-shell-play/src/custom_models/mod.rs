use std::str::FromStr;

use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};

pub mod beatmods;
mod library;
mod md5;
pub mod profiles;
mod selection;
mod session;
mod views;

pub use library::{library_line, size_text, BeatModsInfo, Library, LibraryEntry};
pub use md5::md5_hex;
pub use selection::{
    Choice, FileKey, ModelRef, Part, Selection, APPLY_PLAYER_SETTINGS, GAME, PLAYER_SABER,
};
pub use session::{
    default_name, report_names, url_name, Adds, Command, FileInfo, Models, PartView, Progress,
    MAX_SOURCES,
};
pub use views::{
    add_button, choice_options, choice_settings, entry_uses, entry_views, part_rows, use_buttons,
    ChoiceOption, EntryView, PartRow, UseButton,
};

pub const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModelKind {
    Saber,
    Note,
    Wall,
}

impl ModelKind {
    pub const ALL: [ModelKind; 3] = [ModelKind::Saber, ModelKind::Note, ModelKind::Wall];

    pub fn id(self) -> &'static str {
        match self {
            ModelKind::Saber => "saber",
            ModelKind::Note => "note",
            ModelKind::Wall => "wall",
        }
    }

    pub fn many(self) -> &'static str {
        match self {
            ModelKind::Saber => "sabers",
            ModelKind::Note => "notes",
            ModelKind::Wall => "walls",
        }
    }

    pub fn capital(self) -> &'static str {
        match self {
            ModelKind::Saber => "Saber",
            ModelKind::Note => "Note",
            ModelKind::Wall => "Wall",
        }
    }

    pub fn enabled_key(self) -> &'static str {
        match self {
            ModelKind::Saber => "customSaberEnabled",
            ModelKind::Note => "customNoteEnabled",
            ModelKind::Wall => "customWallEnabled",
        }
    }

    pub fn parts(self) -> u32 {
        Part::of(self)
            .iter()
            .fold(0, |mask, part| mask | part.bit())
    }

    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            ModelKind::Saber => &["saber", "saber2", "whacker", "qsaber"],
            ModelKind::Note => &["bloq", "cyoob", "qbloq"],
            ModelKind::Wall => &["box", "qwall"],
        }
    }

    pub fn formats(self) -> &'static str {
        match self {
            ModelKind::Saber => {
                "CustomSabersLite .saber and .saber2, CustomModels .whacker or legacy Quest .qsaber files."
            }
            ModelKind::Note => {
                "CustomNotes .bloq, CustomModels .cyoob or legacy Quest .qbloq files."
            }
            ModelKind::Wall => "CustomModels .box or legacy Quest .qwall files.",
        }
    }

    pub fn unnamed(self) -> String {
        format!("Custom {}", self.id())
    }
}

impl FromStr for ModelKind {
    type Err = ();

    fn from_str(id: &str) -> Result<ModelKind, ()> {
        ModelKind::ALL
            .into_iter()
            .find(|kind| kind.id() == id)
            .ok_or(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    Browser,
    Native,
}

impl Host {
    pub fn fetches(self, scheme: &str) -> bool {
        matches!(scheme, "http" | "https") || (self == Host::Browser && scheme == "blob")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ModelState {
    #[default]
    Default,
    Loading,
    Converting,
    Active,
    Error,
}

impl ModelState {
    pub fn as_str(self) -> &'static str {
        match self {
            ModelState::Default => "default",
            ModelState::Loading => "loading",
            ModelState::Converting => "converting",
            ModelState::Active => "active",
            ModelState::Error => "error",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelError {
    Cancelled,
    Unconvertible,
    TooBig,
    ConversionTimeout,
    ConverterFailed,
    Scheme,
    Download(u16),
    GpuTimeout,
    Missing,
    NotKept,
    Sealed,
}

impl ModelError {
    pub fn text(self, kind: ModelKind, host: Host) -> String {
        let capital = kind.capital();
        match self {
            ModelError::Cancelled => format!("{capital} conversion cancelled."),
            ModelError::Unconvertible => {
                format!("Choose a nonempty {} file up to 64 MiB.", kind.id())
            }
            ModelError::TooBig => format!("{capital} file exceeds 64 MiB."),
            ModelError::ConversionTimeout => format!("{capital} conversion took too long."),
            ModelError::ConverterFailed => format!("{capital} converter failed."),
            ModelError::Scheme => match host {
                Host::Browser => format!("{capital} URL must use HTTP, HTTPS or blob."),
                Host::Native => format!("{capital} URL must use HTTP or HTTPS."),
            },
            ModelError::Download(status) => format!("{capital} download: HTTP {status}"),
            ModelError::GpuTimeout => format!("{capital} GPU setup took too long."),
            ModelError::Missing => format!("This {} is no longer in My models.", kind.id()),
            ModelError::NotKept => match host {
                Host::Browser => {
                    "Browser storage is unavailable: this file lasts until the page closes.".into()
                }
                Host::Native => "The file couldn't be kept: it lasts until the app closes.".into(),
            },
            ModelError::Sealed => match host {
                Host::Browser => format!("The sealed {} couldn't be opened.", kind.id()),
                Host::Native => format!("Sealed {} files only open on the website.", kind.id()),
            },
        }
    }
}

const URL_KEPT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~')
    .remove(b':')
    .remove(b'/')
    .remove(b'?')
    .remove(b'#')
    .remove(b'@')
    .remove(b'!')
    .remove(b'$')
    .remove(b'&')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')')
    .remove(b'*')
    .remove(b'+')
    .remove(b',')
    .remove(b';')
    .remove(b'=')
    .remove(b'%');

fn url_encoded(url: &str) -> String {
    utf8_percent_encode(url, URL_KEPT).to_string()
}

fn percent_decode(text: &str) -> String {
    percent_decode_str(text).decode_utf8_lossy().into_owned()
}
