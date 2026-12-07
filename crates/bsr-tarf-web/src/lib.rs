//! TournamentAssistant's recordings and live streams for the browser (bsr-format's ta): a wasm module the page loads
//! with its first TARF recording or TA live stream (site/src/app/tarf-shell.ts). Bytes cross as Uint8Array, the
//! page's JSON shapes as JSON text, errors as an Error with the reader's text.
//!
//! Build: `wasm-pack build crates/bsr-tarf-web --target web --out-dir ../../site/src/app/pkg-tarf --release`.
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

/// A TARF recording, read.
#[wasm_bindgen]
pub struct Tarf(tarf::Tarf);

#[wasm_bindgen]
impl Tarf {
    /// The replay as a BSOR file.
    pub fn bsor(&self) -> Vec<u8> {
        self.0.bsor()
    }

    /// Its motion frames.
    #[wasm_bindgen(getter)]
    pub fn frames(&self) -> usize {
        self.0.replay.frames.len()
    }

    #[wasm_bindgen(getter)]
    pub fn events(&self) -> usize {
        self.0.events.len()
    }

    /// It ends before its footer.
    #[wasm_bindgen(getter)]
    pub fn interrupted(&self) -> bool {
        self.0.interrupted
    }

    /// The played characteristic, as BSOR names it.
    #[wasm_bindgen(getter)]
    pub fn mode(&self) -> String {
        self.0.replay.info.mode.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn difficulty(&self) -> String {
        self.0.replay.info.difficulty.clone()
    }

    /// The recorded color scheme as JSON.
    #[wasm_bindgen(getter)]
    pub fn colors(&self) -> Option<String> {
        self.0.colors_json()
    }

    /// The JSON text of the HitScoreVisualizer config the player had selected.
    #[wasm_bindgen(getter)]
    pub fn hsv(&self) -> Option<String> {
        self.0.hsv_json().map(str::to_owned)
    }

    /// The embedded map's file names in the recording's order; undefined without an embedded map.
    #[wasm_bindgen(getter, js_name = mapFileNames)]
    pub fn map_file_names(&self) -> Option<Vec<String>> {
        let files = self.0.map_files.as_ref()?;
        Some(files.iter().map(|f| f.name.clone()).collect())
    }

    /// The embedded map's file `index` (of mapFileNames).
    #[wasm_bindgen(js_name = mapFile)]
    pub fn map_file(&self, index: usize) -> Option<Vec<u8>> {
        let file = self.0.map_files.as_ref()?.get(index)?;
        Some(file.data.clone())
    }
}

/// A TARF file's bytes read; throws for a file that is no TARF recording or a corrupt complete record.
#[wasm_bindgen(js_name = parseTarf)]
pub fn parse_tarf(bytes: &[u8]) -> Result<Tarf, JsError> {
    tarf::parse(bytes).map(Tarf).map_err(error)
}

/// The most bytes a TARF file can hold (what it decodes to at most).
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

/// A TA live packet (ReplayStreamPacket), decoded.
#[wasm_bindgen]
pub struct TaPacket(ReplayStreamPacket);

#[wasm_bindgen]
impl TaPacket {
    #[wasm_bindgen(getter, js_name = streamId)]
    pub fn stream_id(&self) -> String {
        self.0.stream_id.clone()
    }

    /// The player the packet is for ("" when it names none).
    #[wasm_bindgen(getter)]
    pub fn target(&self) -> String {
        self.0.target().to_owned()
    }

    /// Its body; undefined without one.
    #[wasm_bindgen(getter)]
    pub fn kind(&self) -> Option<TaPacketKind> {
        match (&self.0.start, &self.0.chunk, &self.0.end) {
            (Some(_), ..) => Some(TaPacketKind::Start),
            (_, Some(_), _) => Some(TaPacketKind::Chunk),
            (.., Some(_)) => Some(TaPacketKind::End),
            _ => None,
        }
    }

    /// A chunk's or the end's sequence number.
    #[wasm_bindgen(getter)]
    pub fn sequence(&self) -> Option<u64> {
        self.0.sequence()
    }

    /// A start packet's stream; throws for a stream the page cannot play (no BeatSaver hash, a newer protocol) or
    /// another kind of packet. `player_id`: the stream's player when the packet names none.
    pub fn start(&self, player_id: &str) -> Result<TaStart, JsError> {
        let start = self
            .0
            .start
            .as_ref()
            .ok_or_else(|| JsError::new("not a TA start packet"))?;
        Ok(TaStart {
            info: start.info(player_id).map_err(error)?,
            colors: start.colors_json(),
        })
    }

    pub fn chunk(&self) -> Option<TaChunk> {
        self.0.chunk.as_ref().map(|c| TaChunk(c.records()))
    }

    pub fn end(&self) -> Option<TaEnd> {
        self.0.end.as_ref().map(|e| TaEnd(e.summary()))
    }
}

/// A TA live packet's bytes decoded; throws for bytes that are no ReplayStreamPacket.
#[wasm_bindgen(js_name = decodeTaPacket)]
pub fn decode_ta_packet(bytes: &[u8]) -> Result<TaPacket, JsError> {
    live::decode_packet(bytes).map(TaPacket).map_err(error)
}

/// A stream's start: its BSOR ReplayInfo.
#[wasm_bindgen]
pub struct TaStart {
    info: StartInfo,
    colors: Option<String>,
}

#[wasm_bindgen]
impl TaStart {
    /// The page's info object (BSOR's ReplayInfo names) as JSON.
    #[wasm_bindgen(getter)]
    pub fn json(&self) -> String {
        self.info.to_json().stringify()
    }

    /// The streamed sabers' colors as JSON ({saberA, saberB}); undefined without the replay metadata.
    #[wasm_bindgen(getter)]
    pub fn colors(&self) -> Option<String> {
        self.colors.clone()
    }

    /// BSOR's ReplayInfo struct; `score` and `fail_time` the end packet's (0 before it).
    pub fn bytes(&self, score: f64, fail_time: f64) -> Vec<u8> {
        bsor::encode_info(&self.info.bsor(score, fail_time))
    }
}

/// A chunk's records for the player's live feed.
#[wasm_bindgen]
pub struct TaChunk(ChunkRecords);

#[wasm_bindgen]
impl TaChunk {
    /// BSOR frame records (92 bytes each) of the poses with a finite time.
    #[wasm_bindgen(getter)]
    pub fn frames(&self) -> Vec<u8> {
        self.0.frames.clone()
    }

    #[wasm_bindgen(getter, js_name = frameCount)]
    pub fn frame_count(&self) -> usize {
        self.0.frame_count
    }

    /// The first of those frames' time (s).
    #[wasm_bindgen(getter, js_name = firstTime)]
    pub fn first_time(&self) -> Option<f32> {
        self.0.first_time
    }

    /// The BSOR sections of the notes and of the heights, each only when it has records.
    #[wasm_bindgen(getter)]
    pub fn sections(&self) -> Vec<Uint8Array> {
        self.0
            .sections
            .iter()
            .map(|s| Uint8Array::from(&s[..]))
            .collect()
    }

    /// The pauses and resumes with a finite time, as sent.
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
    /// The song time (s).
    #[wasm_bindgen(readonly)]
    pub time: f32,
    #[wasm_bindgen(readonly)]
    pub paused: bool,
}

/// How a stream ended.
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

    /// Failed: the song time it ended at (s); else 0.
    #[wasm_bindgen(getter, js_name = failTime)]
    pub fn fail_time(&self) -> f64 {
        self.0.fail_time
    }
}
