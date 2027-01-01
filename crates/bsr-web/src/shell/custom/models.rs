use bsr_shell_core::json::{self, Json};
use bsr_shell_play::custom_models::beatmods;
use bsr_shell_play::custom_models::profiles;
use bsr_shell_play::custom_models::{
    add_button, choice_settings, entry_views, library_line, md5_hex, part_rows, report_names,
    url_name, use_buttons, Adds, Command, FileInfo, Host, Library, LibraryEntry, ModelError,
    ModelKind, ModelRef, ModelState, Models, Part, Progress, Selection, APPLY_PLAYER_SETTINGS,
    MAX_BYTES, PLAYER_SABER,
};
use wasm_bindgen::prelude::*;

pub(super) fn kind_of(kind: &str) -> Result<ModelKind, JsValue> {
    kind.parse()
        .map_err(|()| JsValue::from_str(&format!("unknown custom model kind {kind:?}")))
}

pub(super) fn parse(text: &str) -> Json {
    json::parse(text).unwrap_or(Json::Null)
}

pub(super) fn text(value: &str) -> Json {
    Json::str(value)
}

pub(super) fn object(pairs: Vec<(&str, Json)>) -> Json {
    Json::Obj(pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

fn page_json(page: &Option<String>) -> Json {
    page.as_deref().map_or(Json::Null, text)
}

fn source_json(source: &ModelRef) -> Json {
    let (kind, value) = match source {
        ModelRef::None => ("none", Json::Null),
        ModelRef::Library(md5) => ("library", text(md5)),
        ModelRef::BeatMods(id) => ("beatmods", Json::Num(*id as f64)),
        ModelRef::Url(url) => ("url", text(url)),
        ModelRef::Sealed(url) => ("sealed", text(url)),
    };
    object(vec![
        ("type", text(kind)),
        ("value", value),
        ("text", text(&source.text())),
    ])
}

#[wasm_bindgen]
#[derive(Clone, Copy)]
pub enum CustomModelError {
    Cancelled = 0,
    Unconvertible = 1,
    TooBig = 2,
    ConversionTimeout = 3,
    ConverterFailed = 4,
    Scheme = 5,
    Download = 6,
    GpuTimeout = 7,
    Missing = 8,
    NotKept = 9,
    Sealed = 10,
}

#[wasm_bindgen]
pub fn custom_model_error(
    kind: &str,
    error: CustomModelError,
    status: Option<u16>,
) -> Result<String, JsValue> {
    let error = match error {
        CustomModelError::Cancelled => ModelError::Cancelled,
        CustomModelError::Unconvertible => ModelError::Unconvertible,
        CustomModelError::TooBig => ModelError::TooBig,
        CustomModelError::ConversionTimeout => ModelError::ConversionTimeout,
        CustomModelError::ConverterFailed => ModelError::ConverterFailed,
        CustomModelError::Scheme => ModelError::Scheme,
        CustomModelError::Download => ModelError::Download(status.unwrap_or(0)),
        CustomModelError::GpuTimeout => ModelError::GpuTimeout,
        CustomModelError::Missing => ModelError::Missing,
        CustomModelError::NotKept => ModelError::NotKept,
        CustomModelError::Sealed => ModelError::Sealed,
    };
    Ok(error.text(kind_of(kind)?, Host::Browser))
}

#[wasm_bindgen]
pub fn custom_model_max_bytes() -> f64 {
    MAX_BYTES as f64
}

/// The version of the converted models this viewer draws, for a site that converts them itself.
#[wasm_bindgen]
pub fn custom_model_pack_version() -> u32 {
    bsr_vivify::pack::VERSION
}

#[wasm_bindgen]
pub fn custom_model_fetches(protocol: &str) -> bool {
    Host::Browser.fetches(protocol.strip_suffix(':').unwrap_or(protocol))
}

#[wasm_bindgen]
pub fn custom_model_md5(bytes: &[u8]) -> String {
    md5_hex(bytes)
}

#[wasm_bindgen]
pub fn custom_model_kind(kind: &str) -> Result<String, JsValue> {
    let kind = kind_of(kind)?;
    let parts = Part::of(kind)
        .iter()
        .map(|p| {
            object(vec![
                ("id", text(p.id())),
                ("key", text(p.key())),
                ("label", text(p.label())),
                ("title", text(p.title())),
            ])
        })
        .collect();
    let buttons = use_buttons(kind)
        .iter()
        .map(|b| object(vec![("label", text(b.label)), ("title", text(b.title))]))
        .collect();
    let platforms = beatmods::platforms(kind)
        .iter()
        .map(|(t, label)| object(vec![("type", text(t)), ("label", text(label))]))
        .collect();
    let sorts = beatmods::Sort::ALL
        .iter()
        .map(|s| object(vec![("id", text(s.id())), ("label", text(s.label()))]))
        .collect();
    Ok(object(vec![
        ("formats", text(kind.formats())),
        (
            "extensions",
            Json::Arr(kind.extensions().iter().map(|e| text(e)).collect()),
        ),
        ("enabledKey", text(kind.enabled_key())),
        ("unnamed", text(&kind.unnamed())),
        ("addButton", Json::Num(add_button(kind) as f64)),
        ("parts", Json::Arr(parts)),
        ("buttons", Json::Arr(buttons)),
        ("platforms", Json::Arr(platforms)),
        ("sorts", Json::Arr(sorts)),
    ])
    .stringify())
}

#[wasm_bindgen]
pub fn custom_use_settings(kind: &str, button: usize, source: &str) -> Result<String, JsValue> {
    let kind = kind_of(kind)?;
    let button = use_buttons(kind)
        .get(button)
        .ok_or_else(|| JsValue::from_str("no such button"))?;
    let pairs = button
        .settings(&ModelRef::parse(source))
        .into_iter()
        .map(|(k, v)| Json::Arr(vec![text(k), v]))
        .collect();
    Ok(Json::Arr(pairs).stringify())
}

#[wasm_bindgen]
pub fn custom_choice_settings(part: &str, value: &str) -> Result<String, JsValue> {
    let part = Part::parse(part).ok_or_else(|| JsValue::from_str("no such part"))?;
    let pairs = choice_settings(part, value)
        .into_iter()
        .map(|(k, v)| Json::Arr(vec![text(k), v]))
        .collect();
    Ok(Json::Arr(pairs).stringify())
}

#[wasm_bindgen]
pub fn custom_profile_keys() -> Vec<String> {
    profiles::profile_keys()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn values_getter(values: &str) -> impl Fn(&str) -> Option<Json> {
    let values = parse(values);
    move |key: &str| values.get(key).cloned()
}

#[wasm_bindgen]
pub fn custom_profile_options(
    profiles_json: &str,
    current: &str,
    values: &str,
    defaults: &str,
) -> String {
    let profiles = parse(profiles_json);
    let changed = profiles::changed(
        Some(&profiles),
        current,
        &values_getter(values),
        &values_getter(defaults),
    );
    Json::Arr(
        profiles::options(Some(&profiles), current, changed)
            .into_iter()
            .map(|(v, l)| Json::Arr(vec![text(&v), text(&l)]))
            .collect(),
    )
    .stringify()
}

#[wasm_bindgen]
pub fn custom_profile_changed(
    profiles_json: &str,
    name: &str,
    values: &str,
    defaults: &str,
) -> bool {
    profiles::changed(
        Some(&parse(profiles_json)),
        name,
        &values_getter(values),
        &values_getter(defaults),
    )
}

#[wasm_bindgen]
pub fn custom_profile_check(profiles_json: &str, name: &str, renaming: Option<String>) -> String {
    match profiles::check_name(Some(&parse(profiles_json)), name, renaming.as_deref()) {
        Ok(name) => object(vec![("name", text(&name))]),
        Err(error) => object(vec![("error", text(error))]),
    }
    .stringify()
}

#[wasm_bindgen]
pub fn custom_profile_save(profiles_json: &str, name: &str, values: &str) -> String {
    profiles::save(Some(&parse(profiles_json)), name, &values_getter(values)).stringify()
}

#[wasm_bindgen]
pub fn custom_profile_rename(profiles_json: &str, from: &str, to: &str) -> String {
    profiles::rename(Some(&parse(profiles_json)), from, to).stringify()
}

#[wasm_bindgen]
pub fn custom_profile_remove(profiles_json: &str, name: &str) -> String {
    profiles::remove(Some(&parse(profiles_json)), name).stringify()
}

#[wasm_bindgen]
pub fn custom_profile_apply(profiles_json: &str, name: &str, defaults: &str) -> String {
    match profiles::apply(Some(&parse(profiles_json)), name, &values_getter(defaults)) {
        Some(pairs) => Json::Arr(
            pairs
                .into_iter()
                .map(|(k, v)| Json::Arr(vec![text(&k), v]))
                .collect(),
        ),
        None => Json::Null,
    }
    .stringify()
}

#[wasm_bindgen]
pub fn custom_library(entries: &str) -> String {
    Library::from_json(&parse(entries)).to_json().stringify()
}

#[wasm_bindgen]
pub fn custom_library_with_files(entries: &str, files: Vec<String>) -> String {
    let mut library = Library::from_json(&parse(entries));
    library.retain_files(|md5| files.iter().any(|file| file == md5));
    library.to_json().stringify()
}

#[wasm_bindgen]
pub fn custom_library_add(entries: &str, entry: &str) -> Result<String, JsValue> {
    let mut library = Library::from_json(&parse(entries));
    let entry = LibraryEntry::from_json(&parse(entry))
        .ok_or_else(|| JsValue::from_str("not a library entry"))?;
    library.add(entry);
    Ok(library.to_json().stringify())
}

#[wasm_bindgen]
pub fn custom_library_find(entries: &str, kind: &str, source: &str) -> Result<String, JsValue> {
    let library = Library::from_json(&parse(entries));
    Ok(library
        .find(kind_of(kind)?, &ModelRef::parse(source))
        .map_or(Json::Null, LibraryEntry::to_json)
        .stringify())
}

#[wasm_bindgen]
pub fn custom_library_line(entries: &str, kind: &str) -> Result<String, JsValue> {
    Ok(library_line(
        &Library::from_json(&parse(entries)),
        kind_of(kind)?,
    ))
}

#[wasm_bindgen]
pub fn custom_ref(source: &str) -> String {
    source_json(&ModelRef::parse(source)).stringify()
}

#[wasm_bindgen]
pub fn custom_url_name(url: &str) -> Option<String> {
    url_name(url)
}

/// The settings that say whether the saber a replay names for its player is drawn.
#[wasm_bindgen]
pub fn custom_player_saber_keys() -> Vec<String> {
    vec![APPLY_PLAYER_SETTINGS.to_owned(), PLAYER_SABER.to_owned()]
}

#[wasm_bindgen]
pub struct CustomSession {
    models: Models,
    adds: Adds,
    /// The ref of the replay's own saber, while it is the one in use.
    player_saber: Option<String>,
}

#[wasm_bindgen]
impl CustomSession {
    #[wasm_bindgen(constructor)]
    pub fn new() -> CustomSession {
        CustomSession {
            models: Models::new(),
            adds: Adds::default(),
            player_saber: None,
        }
    }

    /// `recorded`: the ref of the saber the replay names for its player.
    pub fn select(&mut self, values: &str, recorded: Option<String>) {
        let values = parse(values);
        let (selection, used) =
            Selection::read_recorded(&|key| values.get(key).cloned(), recorded.as_deref());
        self.player_saber = recorded.filter(|_| used);
        self.models.select(selection);
    }

    pub fn retry(&mut self) {
        self.models.retry();
    }

    pub fn commands(&mut self) -> String {
        let commands = self.models.take_commands();
        Json::Arr(
            commands
                .iter()
                .map(|c| match c {
                    Command::Load { file, kind, source } => object(vec![
                        ("op", text("load")),
                        ("file", Json::Num(f64::from(*file))),
                        ("kind", text(kind.id())),
                        ("source", source_json(source)),
                    ]),
                    Command::Forget { file } => object(vec![
                        ("op", text("forget")),
                        ("file", Json::Num(f64::from(*file))),
                    ]),
                    Command::Begin { slot, file, kind } => object(vec![
                        ("op", text("begin")),
                        ("slot", Json::Num(*slot as f64)),
                        ("file", Json::Num(f64::from(*file))),
                        ("kind", text(kind.id())),
                    ]),
                    Command::Parts { slot, mask } => object(vec![
                        ("op", text("parts")),
                        ("slot", Json::Num(*slot as f64)),
                        ("mask", Json::Num(f64::from(*mask))),
                    ]),
                    Command::Clear { slot } => object(vec![
                        ("op", text("clear")),
                        ("slot", Json::Num(*slot as f64)),
                    ]),
                })
                .collect(),
        )
        .stringify()
    }

    pub fn progress(&mut self, file: u32, stage: &str, name: &str, author: &str, icon: &str) {
        let progress = match stage {
            "downloading" => Progress::Downloading,
            "converting" => Progress::Converting,
            _ => Progress::Reading,
        };
        let info = FileInfo {
            name: name.to_owned(),
            author: author.to_owned(),
            icon: icon.to_owned(),
        };
        self.models.progress(file, progress, info);
    }

    pub fn converted(&mut self, file: u32) {
        self.models.converted(file);
    }

    pub fn failed(&mut self, file: u32, error: &str) {
        self.models.failed(file, error);
    }

    pub fn installed(&mut self, slot: usize, report: &str) {
        self.models.installed(slot, parse(report));
    }

    #[wasm_bindgen(js_name = installFailed)]
    pub fn install_failed(&mut self, slot: usize, error: &str) {
        self.models.install_failed(slot, error);
    }

    pub fn installing(&self) -> Vec<u32> {
        self.models
            .installing()
            .into_iter()
            .map(|s| s as u32)
            .collect()
    }

    pub fn settled(&self) -> bool {
        self.models.settled()
    }

    #[wasm_bindgen(js_name = slotFile)]
    pub fn slot_file(&self, slot: usize) -> String {
        match self.models.slot_file(slot) {
            Some((key, report)) => {
                let (name, author) = report_names(report);
                object(vec![
                    ("kind", text(key.kind.id())),
                    ("source", source_json(&key.source)),
                    ("name", text(&name)),
                    ("author", text(&author)),
                ])
            }
            None => Json::Null,
        }
        .stringify()
    }

    pub fn view(&self, kind: &str, entries: &str) -> Result<String, JsValue> {
        let kind = kind_of(kind)?;
        let library = Library::from_json(&parse(entries));
        let parts = part_rows(&self.models, &library, kind)
            .into_iter()
            .map(|row| {
                let v = row.view;
                object(vec![
                    ("part", text(v.part.id())),
                    ("key", text(v.part.key())),
                    ("label", text(v.part.label())),
                    ("title", text(v.part.title())),
                    ("choice", text(&v.choice)),
                    ("state", text(v.state.as_str())),
                    ("name", text(&v.name)),
                    ("author", text(&v.author)),
                    ("icon", text(&v.icon)),
                    ("video", Json::Bool(beatmods::is_video(&v.icon))),
                    ("line", text(&v.line)),
                    ("error", Json::Bool(v.error)),
                    ("page", page_json(&row.page)),
                    (
                        "options",
                        Json::Arr(
                            row.options
                                .iter()
                                .map(|o| Json::Arr(vec![text(&o.value), text(&o.label)]))
                                .collect(),
                        ),
                    ),
                ])
            })
            .collect();
        let entries = entry_views(&self.models, &library, kind)
            .into_iter()
            .map(|e| {
                object(vec![
                    ("md5", text(&e.md5)),
                    ("source", text(&e.source.text())),
                    ("name", text(&e.name)),
                    ("sub", text(&e.sub)),
                    ("icon", text(&e.icon)),
                    ("video", Json::Bool(beatmods::is_video(&e.icon))),
                    ("uses", text(&e.uses)),
                    ("error", text(&e.error)),
                    (
                        "active",
                        Json::Arr(e.active.into_iter().map(Json::Bool).collect()),
                    ),
                    ("page", page_json(&e.page)),
                ])
            })
            .collect();
        Ok(object(vec![
            ("parts", Json::Arr(parts)),
            ("entries", Json::Arr(entries)),
            ("line", text(&library_line(&library, kind))),
        ])
        .stringify())
    }

    pub fn active(&self, kind: &str, source: &str) -> Result<Vec<u8>, JsValue> {
        let kind = kind_of(kind)?;
        let source = ModelRef::parse(source);
        Ok(use_buttons(kind)
            .iter()
            .map(|b| u8::from(b.active(self.models.selection(), &source)))
            .collect())
    }

    /// With the replay's own saber in use, `player: {url, active, error}` too.
    pub fn snapshot(&self, kind: &str) -> Result<String, JsValue> {
        let kind = kind_of(kind)?;
        let mut snapshot = self.models.snapshot(kind);
        if let (ModelKind::Saber, Some(url), Json::Obj(fields)) =
            (kind, &self.player_saber, &mut snapshot)
        {
            let view = self.models.part(Part::SaberLeft);
            let player = object(vec![
                ("url", text(url)),
                (
                    "active",
                    Json::Bool(view.state == ModelState::Active && !view.error),
                ),
                (
                    "error",
                    if view.error {
                        text(&view.line)
                    } else {
                        Json::Null
                    },
                ),
            ]);
            fields.push(("player".to_owned(), player));
        }
        Ok(snapshot.stringify())
    }

    #[wasm_bindgen(js_name = addStart)]
    pub fn add_start(&mut self, kind: &str, line: &str) -> Result<f64, JsValue> {
        Ok(self.adds.start(kind_of(kind)?, line.to_owned()) as f64)
    }

    #[wasm_bindgen(js_name = addFailed)]
    pub fn add_failed(&mut self, kind: &str, error: &str) -> Result<(), JsValue> {
        self.adds.failed(kind_of(kind)?, error.to_owned());
        Ok(())
    }

    #[wasm_bindgen(js_name = addKept)]
    pub fn add_kept(&mut self, kind: &str, add: f64, kept: bool) -> Result<bool, JsValue> {
        Ok(self
            .adds
            .kept(kind_of(kind)?, add as u64, kept, Host::Browser))
    }

    #[wasm_bindgen(js_name = addLine)]
    pub fn add_line(&self, kind: &str) -> Result<String, JsValue> {
        let (line, error) = self.adds.line(kind_of(kind)?).cloned().unwrap_or_default();
        Ok(object(vec![("line", text(&line)), ("error", Json::Bool(error))]).stringify())
    }

    pub fn uploads(&self) -> Vec<String> {
        self.models
            .uploads()
            .into_iter()
            .map(str::to_owned)
            .collect()
    }
}

impl Default for CustomSession {
    fn default() -> CustomSession {
        CustomSession::new()
    }
}
