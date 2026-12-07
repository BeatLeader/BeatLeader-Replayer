//! site/src/app/custom-models.svelte.ts's states and texts: bsr-shell-play's custom_models (a kind's settings, the
//! failures' texts, what its Custom model block says). The page keeps the files, the conversions and the player's
//! slices.

use bsr_shell_core::json::{self, Json};
use bsr_shell_play::custom_models::{self, Host, ModelError, ModelKind, ModelStatus, MAX_BYTES};
use wasm_bindgen::prelude::*;

fn kind_of(kind: &str) -> Result<ModelKind, JsValue> {
    kind.parse()
        .map_err(|()| JsValue::from_str(&format!("unknown custom model kind {kind:?}")))
}

/// Why a custom model failed, in the page's own words ([`custom_model_error`]).
#[wasm_bindgen]
#[derive(Clone, Copy)]
pub enum CustomModelError {
    /// A newer upload or setting took over the conversion.
    Cancelled = 0,
    /// Empty, or over the size limit.
    Unconvertible = 1,
    /// Over the size limit.
    TooBig = 2,
    ConversionTimeout = 3,
    ConverterFailed = 4,
    /// A model URL of a scheme the page doesn't fetch.
    Scheme = 5,
    /// The model URL's HTTP error status (`status`).
    Download = 6,
    GpuTimeout = 7,
    /// On, without a URL or a kept upload.
    NoUpload = 8,
}

/// The failure's text for a model of `kind` ("saber", "note" or "wall"); `status`: a Download's.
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
        CustomModelError::NoUpload => ModelError::NoUpload,
    };
    Ok(error.text(kind_of(kind)?, Host::Browser))
}

/// An uploaded or downloaded file's size limit (bytes).
#[wasm_bindgen]
pub fn custom_model_max_bytes() -> f64 {
    MAX_BYTES as f64
}

/// Whether the page fetches a model URL of this `protocol` (a URL's, with its colon).
#[wasm_bindgen]
pub fn custom_model_fetches(protocol: &str) -> bool {
    Host::Browser.fetches(protocol.strip_suffix(':').unwrap_or(protocol))
}

/// The name of a model file whose own name is unknown ("Custom saber").
#[wasm_bindgen]
pub fn custom_model_unnamed(kind: &str) -> Result<String, JsValue> {
    Ok(kind_of(kind)?.unnamed())
}

/// A kind's state on one player: what its Custom model block says, the model that draws.
#[wasm_bindgen]
pub struct CustomModelStatus(ModelStatus);

#[wasm_bindgen]
impl CustomModelStatus {
    #[wasm_bindgen(constructor)]
    pub fn new(kind: &str) -> Result<CustomModelStatus, JsValue> {
        Ok(CustomModelStatus(ModelStatus::new(
            kind_of(kind)?,
            Host::Browser,
        )))
    }

    /// The kind's "Use uploaded" setting.
    #[wasm_bindgen(getter, js_name = enabledKey)]
    pub fn enabled_key(&self) -> String {
        self.0.kind().enabled_key().to_owned()
    }

    /// The kind's URL setting.
    #[wasm_bindgen(getter, js_name = urlKey)]
    pub fn url_key(&self) -> String {
        self.0.kind().url_key().to_owned()
    }

    /// "default", "loading", "converting", "active" or "error".
    #[wasm_bindgen(getter)]
    pub fn state(&self) -> String {
        self.0.state().as_str().to_owned()
    }

    /// The failure's text ('' for none).
    #[wasm_bindgen(getter)]
    pub fn error(&self) -> String {
        self.0.error().to_owned()
    }

    #[wasm_bindgen(getter)]
    pub fn failed(&self) -> bool {
        self.0.failed()
    }

    /// The status line.
    #[wasm_bindgen(getter)]
    pub fn text(&self) -> String {
        self.0.text()
    }

    /// The model is off: the defaults draw.
    pub fn clear(&mut self) {
        self.0.clear()
    }

    /// On: the URL's or the kept upload's model loads.
    pub fn loading(&mut self) {
        self.0.loading()
    }

    /// A picked file converts.
    pub fn converting(&mut self, file: &str) {
        self.0.converting(file)
    }

    /// The converted file goes into the player.
    pub fn preparing(&mut self, file: &str) {
        self.0.preparing(file)
    }

    /// The model of `file` draws; `report`: the player's custom_report.
    pub fn ready(&mut self, file: &str, report: &str) {
        self.0
            .ready(file, json::parse(report).unwrap_or(Json::Null))
    }

    /// The model that draws serves the settings again.
    pub fn drawn(&mut self) {
        self.0.drawn()
    }

    pub fn fail(&mut self, error: &str) {
        self.0.fail(error)
    }

    /// An upload draws but the browser's storage did not keep its file.
    #[wasm_bindgen(js_name = notKept)]
    pub fn not_kept(&mut self, file: &str) {
        self.0.not_kept(file)
    }

    /// JSON {status, name, author, url, error}; `url`: the kind's URL setting when set.
    pub fn snapshot(&self, url: Option<String>) -> String {
        self.0.snapshot(url.as_deref()).to_json().stringify()
    }
}

/// The ReeSabers categories uploaded models draw instead of.
#[wasm_bindgen]
pub fn custom_uploads(saber: &CustomModelStatus, note: &CustomModelStatus) -> Vec<String> {
    custom_models::uploads(&saber.0, &note.0)
        .into_iter()
        .map(str::to_owned)
        .collect()
}
