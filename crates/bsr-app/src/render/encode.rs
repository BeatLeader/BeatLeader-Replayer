use std::sync::mpsc::{channel, sync_channel, Receiver, SyncSender};
use std::thread::JoinHandle;

use crate::platform::{EncoderSpec, VideoEncoder};

/// Frames waiting for the encoder: the render loop stalls past this.
const QUEUED: usize = 6;

enum Chunk {
    Video(Vec<u8>),
    Audio(Vec<i16>),
    /// The file is complete: finalize it.
    End,
}

/// The platform's encoder on a thread of its own (it stays on the thread that made it, a stage the render loop streams
/// into): video frames and the mix arrive in time order, each stream counted from 0. The file is finalized only by
/// `finish`; an encoder stopped any other way leaves it incomplete.
pub(crate) struct Encoder {
    chunks: SyncSender<Chunk>,
    thread: JoinHandle<Result<(), String>>,
    pub(crate) hardware: bool,
}

impl Encoder {
    pub(crate) fn start(spec: EncoderSpec) -> Result<Encoder, String> {
        let (chunks, received) = sync_channel::<Chunk>(QUEUED);
        let (opened, open_result) = channel();
        let thread = std::thread::Builder::new()
            .name("video encoder".into())
            .spawn(move || {
                let encoder = VideoEncoder::create(&spec);
                let _ = opened.send(encoder.as_ref().map(|e| e.hardware).map_err(String::clone));
                encode(encoder?, &spec, received)
            })
            .map_err(|e| format!("the encoder's thread: {e}"))?;
        let hardware = open_result
            .recv()
            .map_err(|_| "the encoder stopped".to_owned())??;
        Ok(Encoder {
            chunks,
            thread,
            hardware,
        })
    }

    /// False once the encoder stopped: `finish` tells why.
    pub(crate) fn video(&self, nv12: Vec<u8>) -> bool {
        self.chunks.send(Chunk::Video(nv12)).is_ok()
    }

    /// The mix (interleaved f32) as 16-bit samples.
    pub(crate) fn audio(&self, mix: &[f32]) -> bool {
        if mix.is_empty() {
            return true;
        }
        let pcm = mix
            .iter()
            .map(|x| (x.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16)
            .collect();
        self.chunks.send(Chunk::Audio(pcm)).is_ok()
    }

    /// The file is complete once this returns Ok.
    pub(crate) fn finish(self) -> Result<(), String> {
        let _ = self.chunks.send(Chunk::End);
        drop(self.chunks);
        self.thread
            .join()
            .unwrap_or_else(|_| Err("the encoder crashed".into()))
    }
}

/// The encoder's thread: the chunks until the end, or until a write fails or the render loop goes.
fn encode(
    mut encoder: VideoEncoder,
    spec: &EncoderSpec,
    received: Receiver<Chunk>,
) -> Result<(), String> {
    let (mut frames, mut samples) = (0u64, 0u64);
    for chunk in received {
        let written = match chunk {
            Chunk::Video(nv12) => {
                frames += 1;
                encoder.video(&nv12, frames - 1)
            }
            Chunk::Audio(pcm) => {
                let first = samples;
                samples += (pcm.len() / spec.channels as usize) as u64;
                encoder.audio(&pcm, first)
            }
            Chunk::End => return encoder.finish(),
        };
        if let Err(e) = written {
            encoder.discard();
            return Err(e);
        }
    }
    encoder.discard();
    Err("the render stopped before the video was complete".into())
}
