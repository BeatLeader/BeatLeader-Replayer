//! TournamentAssistant's recordings and live streams package, loaded with the page's first TARF or TA live stream.
#![cfg(target_arch = "wasm32")]

use bsr_format::bsor;
use bsr_format::ta::live::{self, ChunkRecords, StartInfo, StreamEnd};
use bsr_format::ta::schema::live::ReplayStreamPacket;
use bsr_format::ta::tarf;
use js_sys::Uint8Array;
use wasm_bindgen::prelude::*;

fn error(e: impl std::fmt::Display) -> JsError {
    JsError::new(&e.to_string())
}

#[wasm_bindgen]
pub struct Tarf(tarf::Tarf);

#[wasm_bindgen]
impl Tarf {
    pub fn bsor(&self) -> Vec<u8> {
        self.0.bsor()
    }

    #[wasm_bindgen(getter)]
    pub fn frames(&self) -> usize {
        self.0.replay.frames.len()
    }

    #[wasm_bindgen(getter)]
    pub fn events(&self) -> usize {
        self.0.events.len()
    }

    #[wasm_bindgen(getter)]
    pub fn interrupted(&self) -> bool {
        self.0.interrupted
    }

    #[wasm_bindgen(getter)]
    pub fn mode(&self) -> String {
        self.0.replay.info.mode.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn difficulty(&self) -> String {
        self.0.replay.info.difficulty.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn colors(&self) -> Option<String> {
        self.0.colors_json()
    }

    #[wasm_bindgen(getter)]
    pub fn hsv(&self) -> Option<String> {
        self.0.hsv_json()
    }

    /// The player's environment effects as the viewer's filter (0 all, 1 strobe filter, 2 none).
    #[wasm_bindgen(getter)]
    pub fn effects(&self) -> Option<i32> {
        self.0.effects_preset()
    }

    /// The shared custom saber as `{guid, url}` JSON.
    #[wasm_bindgen(getter)]
    pub fn saber(&self) -> Option<String> {
        self.0.saber().map(|s| s.to_json())
    }

    #[wasm_bindgen(getter, js_name = mapFileNames)]
    pub fn map_file_names(&self) -> Option<Vec<String>> {
        let files = self.0.map_files.as_ref()?;
        Some(files.iter().map(|f| f.name.clone()).collect())
    }

    #[wasm_bindgen(js_name = mapFile)]
    pub fn map_file(&self, index: usize) -> Option<Vec<u8>> {
        let file = self.0.map_files.as_ref()?.get(index)?;
        Some(file.data.clone())
    }
}

#[wasm_bindgen(js_name = parseTarf)]
pub fn parse_tarf(bytes: &[u8]) -> Result<Tarf, JsError> {
    tarf::parse(bytes).map(Tarf).map_err(error)
}

#[wasm_bindgen(js_name = maxTarfBytes)]
pub fn max_tarf_bytes() -> usize {
    tarf::MAX_DECODED
}

#[wasm_bindgen]
pub enum TaPacketKind {
    Start = "start",
    Chunk = "chunk",
    End = "end",
}

#[wasm_bindgen]
pub struct TaPacket(ReplayStreamPacket);

#[wasm_bindgen]
impl TaPacket {
    #[wasm_bindgen(getter, js_name = streamId)]
    pub fn stream_id(&self) -> String {
        self.0.stream_id.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn target(&self) -> String {
        self.0.target().to_owned()
    }

    #[wasm_bindgen(getter)]
    pub fn kind(&self) -> Option<TaPacketKind> {
        match (&self.0.start, &self.0.chunk, &self.0.end) {
            (Some(_), ..) => Some(TaPacketKind::Start),
            (_, Some(_), _) => Some(TaPacketKind::Chunk),
            (.., Some(_)) => Some(TaPacketKind::End),
            _ => None,
        }
    }

    #[wasm_bindgen(getter)]
    pub fn sequence(&self) -> Option<u64> {
        self.0.sequence()
    }

    pub fn start(&self, player_id: &str) -> Result<TaStart, JsError> {
        let start = self
            .0
            .start
            .as_ref()
            .ok_or_else(|| JsError::new("not a TA start packet"))?;
        Ok(TaStart {
            info: start.info(player_id).map_err(error)?,
            colors: start.colors_json(),
            hsv: start.hsv_json(),
            effects: start.effects_preset(),
            saber: start.saber().map(|s| s.to_json()),
        })
    }

    pub fn chunk(&self) -> Option<TaChunk> {
        self.0.chunk.as_ref().map(|c| TaChunk(c.records()))
    }

    pub fn end(&self) -> Option<TaEnd> {
        self.0.end.as_ref().map(|e| TaEnd(e.summary()))
    }
}

#[wasm_bindgen(js_name = decodeTaPacket)]
pub fn decode_ta_packet(bytes: &[u8]) -> Result<TaPacket, JsError> {
    live::decode_packet(bytes).map(TaPacket).map_err(error)
}

#[wasm_bindgen]
pub struct TaStart {
    info: StartInfo,
    colors: Option<String>,
    hsv: Option<String>,
    effects: Option<i32>,
    saber: Option<String>,
}

#[wasm_bindgen]
impl TaStart {
    #[wasm_bindgen(getter)]
    pub fn json(&self) -> String {
        self.info.to_json().stringify()
    }

    #[wasm_bindgen(getter)]
    pub fn colors(&self) -> Option<String> {
        self.colors.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn hsv(&self) -> Option<String> {
        self.hsv.clone()
    }

    /// The player's environment effects as the viewer's filter (0 all, 1 strobe filter, 2 none).
    #[wasm_bindgen(getter)]
    pub fn effects(&self) -> Option<i32> {
        self.effects
    }

    /// The shared custom saber as `{guid, url, fileName?}` JSON.
    #[wasm_bindgen(getter)]
    pub fn saber(&self) -> Option<String> {
        self.saber.clone()
    }

    pub fn bytes(&self, score: f64, fail_time: f64) -> Vec<u8> {
        bsor::encode_info(&self.info.bsor(score, fail_time))
    }
}

#[wasm_bindgen]
pub struct TaChunk(ChunkRecords);

#[wasm_bindgen]
impl TaChunk {
    #[wasm_bindgen(getter)]
    pub fn frames(&self) -> Vec<u8> {
        self.0.frames.clone()
    }

    #[wasm_bindgen(getter, js_name = frameCount)]
    pub fn frame_count(&self) -> usize {
        self.0.frame_count
    }

    #[wasm_bindgen(getter, js_name = firstTime)]
    pub fn first_time(&self) -> Option<f32> {
        self.0.first_time
    }

    #[wasm_bindgen(getter, js_name = earliestNote)]
    pub fn earliest_note(&self) -> Option<f32> {
        self.0.earliest_note
    }

    #[wasm_bindgen(getter)]
    pub fn sections(&self) -> Vec<Uint8Array> {
        self.0
            .sections
            .iter()
            .map(|s| Uint8Array::from(&s[..]))
            .collect()
    }

    #[wasm_bindgen(getter)]
    pub fn pauses(&self) -> Vec<TaPause> {
        self.0
            .pauses
            .iter()
            .map(|p| TaPause {
                time: p.time,
                paused: p.paused,
            })
            .collect()
    }
}

#[wasm_bindgen]
#[derive(Clone, Copy)]
pub struct TaPause {
    #[wasm_bindgen(readonly)]
    pub time: f32,
    #[wasm_bindgen(readonly)]
    pub paused: bool,
}

#[wasm_bindgen]
pub struct TaEnd(StreamEnd);

#[wasm_bindgen]
impl TaEnd {
    #[wasm_bindgen(getter)]
    pub fn score(&self) -> u32 {
        self.0.score
    }

    /// The player's end code: 1 passed, 2 failed, 4 quit, 0 otherwise.
    #[wasm_bindgen(getter)]
    pub fn completion(&self) -> u8 {
        self.0.completion
    }

    #[wasm_bindgen(getter, js_name = failTime)]
    pub fn fail_time(&self) -> f64 {
        self.0.fail_time
    }
}
