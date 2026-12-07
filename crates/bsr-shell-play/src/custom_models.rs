//! Models uploaded from the mods (sabers, notes, walls): a kind's names and settings, and what its Custom model block
//! says while the model converts, loads, draws or failed (site/src/app/custom-models.svelte.ts's states and texts).

use std::str::FromStr;

use bsr_shell_core::json::Json;

/// An uploaded or downloaded file's size limit.
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelKind {
    Saber,
    Note,
    Wall,
}

impl ModelKind {
    pub const ALL: [ModelKind; 3] = [ModelKind::Saber, ModelKind::Note, ModelKind::Wall];

    /// The player's and the converter's name, and the texts' singular.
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

    fn files(self) -> &'static str {
        match self {
            ModelKind::Saber => ".saber, .whacker or .qsaber",
            ModelKind::Note => ".cyoob or .qbloq",
            ModelKind::Wall => ".box or .qwall",
        }
    }

    pub fn enabled_key(self) -> &'static str {
        match self {
            ModelKind::Saber => "customSaberEnabled",
            ModelKind::Note => "customNoteEnabled",
            ModelKind::Wall => "customWallEnabled",
        }
    }

    pub fn url_key(self) -> &'static str {
        match self {
            ModelKind::Saber => "customSaberUrl",
            ModelKind::Note => "customNoteUrl",
            ModelKind::Wall => "customWallUrl",
        }
    }

    /// The name of a file whose own name is unknown (a URL without a file name, a stored file without one).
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

/// Where a model's file is kept and fetched from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    /// The page: the browser's storage, blob URLs too.
    Browser,
    /// The app: a file beside the settings.
    Native,
}

impl Host {
    /// A model URL's scheme (without its colon) the host fetches.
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

/// Why a model failed, where the texts are the page's own (the converter and the player say their own).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelError {
    /// A newer upload or setting took over the conversion.
    Cancelled,
    /// Empty, or over [`MAX_BYTES`].
    Unconvertible,
    /// Over [`MAX_BYTES`].
    TooBig,
    ConversionTimeout,
    ConverterFailed,
    /// A model URL of a scheme the host doesn't fetch.
    Scheme,
    /// The model URL's HTTP error status.
    Download(u16),
    GpuTimeout,
    /// On, without a URL or a kept upload.
    NoUpload,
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
            ModelError::ConversionTimeout => format!(
                "{capital} conversion took too long. The previous selection is still available."
            ),
            ModelError::ConverterFailed => format!("{capital} converter failed."),
            ModelError::Scheme => match host {
                Host::Browser => format!("{capital} URL must use HTTP, HTTPS or blob."),
                Host::Native => format!("{capital} URL must use HTTP or HTTPS."),
            },
            ModelError::Download(status) => format!("{capital} download: HTTP {status}"),
            ModelError::GpuTimeout => format!("{capital} GPU setup took too long."),
            ModelError::NoUpload => format!(
                "Upload a {} file to choose your custom {}.",
                kind.files(),
                kind.many()
            ),
        }
    }
}

/// The model that draws: its file's name and the player's custom_report.
#[derive(Clone, Debug, PartialEq)]
struct Active {
    file: String,
    report: Json,
}

/// What a kind's Custom model block shows: the state, the error, the line while something is under way (Converting
/// ..., Preparing ...) or after an upload whose file could not be kept, and the model that draws.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelStatus {
    kind: ModelKind,
    host: Host,
    state: ModelState,
    error: String,
    line: String,
    active: Option<Active>,
}

/// [`ModelStatus::snapshot`]'s: the embed's and the compositor's view of a kind.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub status: ModelState,
    pub name: Option<String>,
    pub author: Option<String>,
    pub url: Option<String>,
    pub error: Option<String>,
}

impl Snapshot {
    pub fn to_json(&self) -> Json {
        let text = |value: &Option<String>| value.as_deref().map_or(Json::Null, Json::str);
        Json::Obj(vec![
            ("status".into(), Json::str(self.status.as_str())),
            ("name".into(), text(&self.name)),
            ("author".into(), text(&self.author)),
            ("url".into(), text(&self.url)),
            ("error".into(), text(&self.error)),
        ])
    }
}

/// A report value as JS's `||` keeps it: its text when truthy.
fn truthy_text(value: Option<&Json>) -> Option<String> {
    value.filter(|v| v.truthy()).map(Json::to_js_string)
}

impl ModelStatus {
    pub fn new(kind: ModelKind, host: Host) -> ModelStatus {
        ModelStatus {
            kind,
            host,
            state: ModelState::Default,
            error: String::new(),
            line: String::new(),
            active: None,
        }
    }

    pub fn kind(&self) -> ModelKind {
        self.kind
    }

    pub fn state(&self) -> ModelState {
        self.state
    }

    pub fn error(&self) -> &str {
        &self.error
    }

    pub fn failed(&self) -> bool {
        !self.error.is_empty()
    }

    fn is_active(&self) -> bool {
        self.active.is_some()
    }

    /// The report's `model` (name, author and the kind's fields) while a custom model draws.
    fn model(&self) -> Option<&Json> {
        self.active
            .as_ref()?
            .report
            .get("model")
            .filter(|model| model.truthy())
    }

    /// The model is off: the defaults draw.
    pub fn clear(&mut self) {
        self.state = ModelState::Default;
        self.error.clear();
        self.line.clear();
        self.active = None;
    }

    /// On: the URL's or the kept upload's model loads.
    pub fn loading(&mut self) {
        self.state = ModelState::Loading;
        self.error.clear();
        self.line = format!("Loading custom {}…", self.kind.many());
    }

    /// A picked file converts.
    pub fn converting(&mut self, file: &str) {
        self.state = ModelState::Converting;
        self.error.clear();
        self.line = format!("Converting {file}…");
    }

    /// The converted file goes into the player.
    pub fn preparing(&mut self, file: &str) {
        self.state = ModelState::Loading;
        self.line = format!("Preparing {file}…");
    }

    /// The model of `file` draws; `report`: the player's custom_report.
    pub fn ready(&mut self, file: &str, report: Json) {
        self.state = ModelState::Active;
        self.error.clear();
        self.line.clear();
        let file = file.to_owned();
        self.active = Some(Active { file, report });
    }

    /// The model that draws serves the settings again.
    pub fn drawn(&mut self) {
        self.state = ModelState::Active;
        self.line.clear();
    }

    /// `error`: [`ModelError::text`]'s, or the converter's or the player's message. A model that drew keeps drawing.
    pub fn fail(&mut self, error: &str) {
        self.state = if self.active.is_some() {
            ModelState::Active
        } else {
            ModelState::Error
        };
        self.error = error.to_owned();
        self.line.clear();
    }

    /// An upload draws but its file could not be kept for the next start.
    pub fn not_kept(&mut self, file: &str) {
        self.line = match self.host {
            Host::Browser => format!(
                "Using {file}. Browser storage is unavailable; upload it again after reloading."
            ),
            Host::Native => {
                format!(
                    "Using {file}. The file couldn't be kept; upload it again after restarting."
                )
            }
        };
    }

    fn name(&self) -> Option<String> {
        let active = self.active.as_ref()?;
        let name = truthy_text(self.model().and_then(|model| model.get("name")));
        Some(name.unwrap_or_else(|| active.file.clone()))
    }

    fn author(&self) -> Option<String> {
        truthy_text(self.model().and_then(|model| model.get("author")))
    }

    /// The block's status line.
    pub fn text(&self) -> String {
        if !self.line.is_empty() {
            return self.line.clone();
        }
        if !self.error.is_empty() {
            return self.error.clone();
        }
        let Some(active) = &self.active else {
            return format!("Using the default {}.", self.kind.many());
        };
        let name = self.name().unwrap_or_default();
        let author = self
            .author()
            .map(|author| format!(" by {author}"))
            .unwrap_or_default();
        let failed = active
            .report
            .get("stats")
            .and_then(|stats| stats.get("programs_failed"))
            .is_some_and(Json::truthy);
        let failed = if failed {
            " (some effects could not be translated)"
        } else {
            ""
        };
        format!("Using {name}{author}{failed}.")
    }

    /// `url`: the kind's URL setting when set.
    pub fn snapshot(&self, url: Option<&str>) -> Snapshot {
        let text = |value: &str| (!value.is_empty()).then(|| value.to_owned());
        Snapshot {
            status: self.state,
            name: self.name().and_then(|name| text(&name)),
            author: self.author(),
            url: url.and_then(text),
            error: text(&self.error),
        }
    }
}

/// The ReeSabers categories uploaded models draw instead of: sabers, notes and, with a note model's own bomb, bombs.
pub fn uploads(saber: &ModelStatus, note: &ModelStatus) -> Vec<&'static str> {
    let bomb = note
        .model()
        .and_then(|model| model.get("bomb"))
        .is_some_and(Json::truthy);
    [
        (saber.is_active(), "sabers"),
        (note.is_active(), "notes"),
        (bomb, "bombs"),
    ]
    .into_iter()
    .filter_map(|(on, category)| on.then_some(category))
    .collect()
}
