use bsr_shell_core::json::{self, Json};
use bsr_shell_play::custom_models::{self, Host, ModelError, ModelKind, ModelStatus, MAX_BYTES};
use wasm_bindgen::prelude::*;

fn kind_of(kind: &str) -> Result<ModelKind, JsValue> {
    kind.parse()
        .map_err(|()| JsValue::from_str(&format!("unknown custom model kind {kind:?}")))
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
    NoUpload = 8,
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
        CustomModelError::NoUpload => ModelError::NoUpload,
    };
    Ok(error.text(kind_of(kind)?, Host::Browser))
}

#[wasm_bindgen]
pub fn custom_model_max_bytes() -> f64 {
    MAX_BYTES as f64
}

#[wasm_bindgen]
pub fn custom_model_fetches(protocol: &str) -> bool {
    Host::Browser.fetches(protocol.strip_suffix(':').unwrap_or(protocol))
}

#[wasm_bindgen]
pub fn custom_model_unnamed(kind: &str) -> Result<String, JsValue> {
    Ok(kind_of(kind)?.unnamed())
}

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

    #[wasm_bindgen(getter, js_name = enabledKey)]
    pub fn enabled_key(&self) -> String {
        self.0.kind().enabled_key().to_owned()
    }

    #[wasm_bindgen(getter, js_name = urlKey)]
    pub fn url_key(&self) -> String {
        self.0.kind().url_key().to_owned()
    }

    #[wasm_bindgen(getter)]
    pub fn state(&self) -> String {
        self.0.state().as_str().to_owned()
    }

    #[wasm_bindgen(getter)]
    pub fn error(&self) -> String {
        self.0.error().to_owned()
    }

    #[wasm_bindgen(getter)]
    pub fn failed(&self) -> bool {
        self.0.failed()
    }

    #[wasm_bindgen(getter)]
    pub fn text(&self) -> String {
        self.0.text()
    }

    pub fn clear(&mut self) {
        self.0.clear()
    }

    pub fn loading(&mut self) {
        self.0.loading()
    }

    pub fn converting(&mut self, file: &str) {
        self.0.converting(file)
    }

    pub fn preparing(&mut self, file: &str) {
        self.0.preparing(file)
    }

    pub fn ready(&mut self, file: &str, report: &str) {
        self.0
            .ready(file, json::parse(report).unwrap_or(Json::Null))
    }

    pub fn drawn(&mut self) {
        self.0.drawn()
    }

    pub fn fail(&mut self, error: &str) {
        self.0.fail(error)
    }

    #[wasm_bindgen(js_name = notKept)]
    pub fn not_kept(&mut self, file: &str) {
        self.0.not_kept(file)
    }

    pub fn snapshot(&self, url: Option<String>) -> String {
        self.0.snapshot(url.as_deref()).to_json().stringify()
    }
}

#[wasm_bindgen]
pub fn custom_uploads(saber: &CustomModelStatus, note: &CustomModelStatus) -> Vec<String> {
    custom_models::uploads(&saber.0, &note.0)
        .into_iter()
        .map(str::to_owned)
        .collect()
}
