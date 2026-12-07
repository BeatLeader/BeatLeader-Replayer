use std::io::SeekFrom;
use std::sync::mpsc::Receiver;

/// A streamed song's bytes (song.ts loadPushed). Failed: the rest won't come, what arrived plays.
pub(crate) enum SongPiece {
    Data(Vec<u8>),
    End,
    Failed(String),
}

pub(crate) enum SongInput {
    Bytes(Vec<u8>),
    Stream(Receiver<SongPiece>),
}

/// Read + Seek over the bytes so far: a read waits for its bytes until the stream ends. All bytes are kept (Ogg's
/// reader seeks back over a page header it read too far).
pub(super) struct SongReader {
    pub(super) bytes: Vec<u8>,
    position: usize,
    pieces: Option<Receiver<SongPiece>>,
    pub(super) streamed: bool,
}

impl SongReader {
    pub(super) fn new(input: SongInput) -> SongReader {
        match input {
            SongInput::Bytes(bytes) => SongReader {
                bytes,
                position: 0,
                pieces: None,
                streamed: false,
            },
            SongInput::Stream(pieces) => SongReader {
                bytes: Vec::new(),
                position: 0,
                pieces: Some(pieces),
                streamed: true,
            },
        }
    }

    /// Waits until `len` bytes are in or the stream ended (what arrived is then the file).
    pub(super) fn wait_for(&mut self, len: usize) {
        while self.bytes.len() < len {
            let Some(pieces) = &self.pieces else { return };
            match pieces.recv() {
                Ok(SongPiece::Data(data)) => self.bytes.extend_from_slice(&data),
                Ok(SongPiece::End) | Err(_) => self.pieces = None,
                Ok(SongPiece::Failed(e)) => {
                    eprintln!(
                        "The song's download stopped at {} bytes ({e})",
                        self.bytes.len()
                    );
                    self.pieces = None;
                }
            }
        }
    }

    /// Every byte, once the stream ended.
    pub(super) fn into_all_bytes(mut self) -> Vec<u8> {
        self.wait_for(usize::MAX);
        self.bytes
    }
}

impl std::io::Read for SongReader {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        // short only at the end, as a file's read
        self.wait_for(self.position + out.len());
        let n = out
            .len()
            .min(self.bytes.len().saturating_sub(self.position));
        out[..n].copy_from_slice(&self.bytes[self.position..self.position + n]);
        self.position += n;
        Ok(n)
    }
}

impl std::io::Seek for SongReader {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let position = match to {
            SeekFrom::Start(p) => p as i64,
            SeekFrom::Current(delta) => self.position as i64 + delta,
            SeekFrom::End(delta) => {
                self.wait_for(usize::MAX);
                self.bytes.len() as i64 + delta
            }
        };
        if position < 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "a seek before the start",
            ));
        }
        self.position = position as usize;
        Ok(self.position as u64)
    }
}
