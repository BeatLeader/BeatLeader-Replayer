//! What arrives over frames: the CustomLevels searches, the map folder's song and the map zip as they download, and
//! the zip's song entry as it inflates.

use std::sync::mpsc::{channel, Receiver};

use bsr_player::Player;
use bsr_shell_core::loading::{LoadFailure, MapFolder};
use bsr_shell_core::sources;

use super::{Loader, Song, ZipError};
use crate::audio::SongPiece;
use crate::background::Task;
use crate::local_maps::by_hash::Found;
use crate::net::{Net, Stream};

/// The map folder's song downloading into the song's decode.
pub(super) struct SongDownload {
    pub(super) rx: Receiver<Stream>,
    pub(super) url: String,
    pub(super) bytes: usize,
}

/// A map zip pushed into the player as it downloads; `fallbacks` are tried when it fails before its first bytes.
/// Vivify's bundles read the whole zip.
pub(super) struct ZipDownload {
    pub(super) rx: Receiver<Stream>,
    pub(super) url: String,
    pub(super) fallbacks: Vec<String>,
    pub(super) bytes: Vec<u8>,
}

/// The running CustomLevels search: its answer, the hash, the mirror's folder to download from otherwise.
pub(super) struct LocalFind {
    pub(super) task: Task<Found>,
    pub(super) hash: String,
    pub(super) folder: MapFolder,
}

/// The second CustomLevels search once the downloads failed, with the downloads' failure.
pub(super) struct LocalRetry {
    pub(super) task: Task<Found>,
    pub(super) failure: String,
}

enum StreamEnd {
    Done {
        from: &'static str,
        status: Option<u16>,
        ms: f64,
        bytes: usize,
    },
    Failed {
        status: Option<u16>,
        message: String,
    },
}

/// Hands each piece that arrived to `piece`; the end once it came.
fn take_pieces(rx: &Receiver<Stream>, mut piece: impl FnMut(Vec<u8>)) -> Option<StreamEnd> {
    while let Ok(m) = rx.try_recv() {
        match m {
            Stream::Data(b) => piece(b),
            Stream::Done {
                from,
                status,
                ms,
                bytes,
            } => {
                return Some(StreamEnd::Done {
                    from,
                    status,
                    ms,
                    bytes,
                })
            }
            Stream::Failed {
                status, message, ..
            } => return Some(StreamEnd::Failed { status, message }),
        }
    }
    None
}

fn log_search(hash: &str, retry: bool, found: &Found) {
    let mut line = serde_json::json!({"event": "customLevels", "hash": hash, "found": found.dir.as_ref().map(|d| d.display().to_string()), "attempted": found.attempted, "folders": found.folders, "hashed": found.hashed, "fromCache": found.from_cache, "ms": (found.ms * 10.0).round() / 10.0});
    if retry {
        line["retry"] = true.into();
    }
    println!("{line}");
}

impl Loader {
    /// Once per frame: the CustomLevels searches, the folder's song download and the zip download.
    pub fn poll_downloads(&mut self, player: &mut Player, net: &mut Net) {
        self.poll_local_find(player, net);
        self.poll_local_retry(player);
        self.poll_song_download();
        if self.zip_download.is_some() {
            self.poll_zip(player, net);
        }
    }

    /// A map found in CustomLevels loads as a local map; else (or when it doesn't load) the downloads.
    fn poll_local_find(&mut self, player: &mut Player, net: &mut Net) {
        let Some(done) = self.local_find.as_mut().and_then(|f| f.task.poll()) else {
            return;
        };
        let LocalFind { hash, folder, .. } = self.local_find.take().unwrap();
        let Some(found) = done else {
            return;
        };
        log_search(&hash, false, &found);
        let loaded = match &found.dir {
            Some(dir) => match self.load_local(player, dir, true) {
                Ok(()) => true,
                Err(e) => {
                    eprintln!("Could not load the map from the CustomLevels folder: {e}");
                    player.map_reset();
                    self.environment = None;
                    self.local = None;
                    self.map_complete = false;
                    self.map_ready = false;
                    false
                }
            },
            None => false,
        };
        if loaded {
            self.mark("customLevels");
            let id = sources::normalize_hash(&hash);
            self.map_hash = id.get(..40).map(str::to_lowercase);
        } else {
            self.load_map_net(net, &hash, folder);
        }
    }

    fn poll_local_retry(&mut self, player: &mut Player) {
        let Some(done) = self.local_retry.as_mut().and_then(|f| f.task.poll()) else {
            return;
        };
        let LocalRetry { failure, .. } = self.local_retry.take().unwrap();
        let Some(found) = done else {
            return;
        };
        let hash = self.map_lookup.clone().unwrap_or_default();
        log_search(&hash, true, &found);
        match &found.dir {
            Some(dir) => match self.load_local(player, dir, true) {
                Ok(()) => {
                    self.mark("customLevels");
                    let id = sources::normalize_hash(&hash);
                    self.map_hash = id.get(..40).map(str::to_lowercase);
                }
                Err(e) => {
                    eprintln!("Could not load the map from the CustomLevels folder: {e}");
                    player.map_reset();
                    self.environment = None;
                    self.local = None;
                    self.fail(&LoadFailure::NotInCustomLevels.to_string());
                }
            },
            None if found.attempted => self.fail(&LoadFailure::NotInCustomLevels.to_string()),
            None => self.fail(&failure),
        }
    }

    fn poll_song_download(&mut self) {
        let Some(d) = &mut self.song_download else {
            return;
        };
        let SongDownload {
            rx,
            url,
            bytes: received,
        } = d;
        let pieces = &self.song_pieces;
        let end = take_pieces(rx, |b| {
            *received += b.len();
            if let Some(tx) = pieces {
                let _ = tx.send(SongPiece::Data(b));
            }
        });
        let Some(end) = end else {
            return;
        };
        let piece = match end {
            StreamEnd::Done {
                from,
                status,
                ms,
                bytes,
            } => {
                println!(
                    "{}",
                    serde_json::json!({"event": "request", "url": url, "from": from, "status": status, "ms": (ms * 10.0).round() / 10.0, "bytes": bytes, "error": null, "streamed": true})
                );
                SongPiece::End
            }
            StreamEnd::Failed { status, message } => {
                println!(
                    "{}",
                    serde_json::json!({"event": "request", "url": url, "from": "net", "status": status, "ms": null, "bytes": received, "error": message, "streamed": true})
                );
                SongPiece::Failed(message)
            }
        };
        if let Some(tx) = self.song_pieces.take() {
            let _ = tx.send(piece);
        }
        self.song_download = None;
        self.mark("songDownloaded");
    }

    /// One frame's zip pieces, and its end.
    fn poll_zip(&mut self, player: &mut Player, net: &mut Net) {
        let Some(mut z) = self.zip_download.take() else {
            return;
        };
        let mut pieces = Vec::new();
        let end = take_pieces(&z.rx, |b| pieces.push(b));
        for p in pieces {
            if z.bytes.is_empty() {
                self.zip_url = Some(z.url.clone());
                self.mark("zipResponse");
            }
            z.bytes.extend_from_slice(&p);
            if !self.zip_piece(player, &p) {
                return;
            }
        }
        match end {
            None => self.zip_download = Some(z),
            Some(StreamEnd::Failed { status, message }) => {
                println!(
                    "{}",
                    serde_json::json!({"event": "request", "url": z.url, "from": "net", "status": status, "ms": null, "bytes": z.bytes.len(), "error": message, "streamed": true})
                );
                if z.bytes.is_empty() {
                    self.fetch_zip(net, z.fallbacks);
                } else {
                    self.zip_failed(ZipError::Text(message));
                }
            }
            Some(StreamEnd::Done {
                from,
                status,
                ms,
                bytes,
            }) => {
                println!(
                    "{}",
                    serde_json::json!({"event": "request", "url": z.url, "from": from, "status": status, "ms": (ms * 10.0).round() / 10.0, "bytes": bytes, "error": null, "streamed": true})
                );
                self.zip_ended(player, z.bytes);
            }
        }
    }

    /// False when the load failed.
    fn zip_piece(&mut self, player: &mut Player, piece: &[u8]) -> bool {
        if let Err(e) = player.map_zip_push(piece) {
            self.zip_failed(ZipError::Text(e.0));
            return false;
        }
        if let Err(e) = self.choose_from_info(player) {
            self.zip_failed(ZipError::Text(e));
            return false;
        }
        self.feed_song(player);
        self.environment_from_zip(player);
        if !self.map_ready {
            match player.map_ready() {
                Ok(true) => {
                    self.mark("mapFiles");
                    self.map_done(player);
                }
                Ok(false) => {}
                Err(e) => {
                    self.zip_failed(ZipError::Text(e.0));
                    return false;
                }
            }
        }
        true
    }

    fn zip_ended(&mut self, player: &mut Player, zip: Vec<u8>) {
        self.mark("zip");
        if let Err(e) = player.map_zip_end() {
            self.zip_failed(ZipError::Text(e.0));
            return;
        }
        if let Err(e) = self.choose_from_info(player) {
            self.zip_failed(ZipError::Text(e));
            return;
        }
        if self.preview_unchosen() {
            self.zip_failed(ZipError::Text(LoadFailure::NoZipMap.to_string()));
            return;
        }
        self.feed_song(player);
        self.environment_from_zip(player);
        if !self.map_ready {
            // Fails when the archive lacks the played difficulty.
            if let Err(e) = player.map_ready() {
                self.zip_failed(ZipError::Text(e.0));
                return;
            }
            self.mark("mapFiles");
            self.map_done(player);
        }
        self.zip = Some(zip);
        self.map_complete = true;
        self.whole_zip_song(player);
    }

    /// The zip's song entry into the decode as it inflates. When the entry guessed before Info.dat was another file,
    /// a new stream starts from the right one's start.
    fn feed_song(&mut self, player: &mut Player) {
        if !self.stream_songs {
            return;
        }
        if player.song_restart() && self.song_streamed {
            self.song_pieces = None;
            self.new_song_stream();
            self.mark("songRestart");
        }
        if let Some(bytes) = player.song_bytes() {
            if !self.song_streamed {
                self.new_song_stream();
            }
            if let Some(tx) = &self.song_pieces {
                let _ = tx.send(SongPiece::Data(bytes));
            }
        }
        if self.song_streamed && player.song_done() {
            if let Some(tx) = self.song_pieces.take() {
                let _ = tx.send(SongPiece::End);
                self.mark("songInflated");
            }
        }
    }

    pub(super) fn new_song_stream(&mut self) {
        let (tx, rx) = channel();
        self.song_pieces = Some(tx);
        self.song = Some(Song::Stream(rx));
        if !self.song_streamed {
            self.mark("songStream");
        }
        self.song_streamed = true;
    }

    /// An unstreamed zip song entry, taken whole once the session and the whole zip are both in.
    pub(super) fn whole_zip_song(&mut self, player: &mut Player) {
        if self.song.is_none()
            && self.map_complete
            && self.session.is_some()
            && !self.song_streamed
            && !self.whole_song_taken
        {
            self.whole_song_taken = true;
            self.song = Some(player.take_song().map_or(Song::None, Song::Bytes));
        }
    }
}
