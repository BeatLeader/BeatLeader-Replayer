//! The player's state reports (JSON texts from bsr-player).

use serde::Deserialize;

use crate::net::json;

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct ChromaCapability {
    #[serde(deserialize_with = "json::flag")]
    pub required: bool,
    #[serde(deserialize_with = "json::flag")]
    pub suggested: bool,
    #[serde(deserialize_with = "json::flag")]
    pub legacy: bool,
    /// Follows Disable Chroma events.
    #[serde(deserialize_with = "json::flag")]
    pub active: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct AudioLinkState {
    #[serde(deserialize_with = "json::flag")]
    pub wanted: bool,
    #[serde(deserialize_with = "json::flag")]
    pub reads: bool,
    #[serde(deserialize_with = "json::object")]
    pub analysis: AudioLinkAnalysis,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct AudioLinkAnalysis {
    #[serde(deserialize_with = "json::flag")]
    pub exact: bool,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct ReplayStatus {
    #[serde(rename = "framesComplete", deserialize_with = "json::opt_bool")]
    pub frames_complete: Option<bool>,
    #[serde(rename = "framesReceived", deserialize_with = "json::opt_u64")]
    pub frames_received: Option<u64>,
    #[serde(rename = "frameCount", deserialize_with = "json::opt_u64")]
    pub frame_count: Option<u64>,
    #[serde(rename = "lastFrameTime", deserialize_with = "json::opt_number")]
    pub last_frame_time: Option<f64>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct EnvPart {
    #[serde(deserialize_with = "json::string")]
    pub key: String,
    #[serde(deserialize_with = "json::string")]
    pub name: String,
    #[serde(deserialize_with = "json::string")]
    pub group: String,
}

pub(super) fn parse<T: serde::de::DeserializeOwned + Default>(text: &str) -> T {
    json::parse(text.as_bytes()).unwrap_or_default()
}
