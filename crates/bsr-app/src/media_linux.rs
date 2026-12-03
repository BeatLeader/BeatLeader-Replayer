//! Linux media controls: an MPRIS player on the session bus (`.instance<pid>` appended when the name is taken), served
//! by zbus on its own thread; calls are queued for the frame loop. Play and Pause act only when they change the state,
//! Stop pauses; the art is a file:// URL of the cover written into the cache folder; the position runs on by the rate
//! while playing, Seeked on a jump; the app's state goes out with PropertiesChanged.

use super::{Command, State};
use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

const PATH: &str = "/org/mpris/MediaPlayer2";
const BASE_NAME: &str = "org.mpris.MediaPlayer2.beatleader_replays";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

#[derive(Default)]
struct Shared {
    has_track: bool,
    playing: bool,
    title: String,
    artist: String,
    album: String,
    art_url: Option<String>,
    length_us: i64,
    position_us: i64,
    position_at: Option<std::time::Instant>,
    rate: f64,
    track: u64,
}

impl Shared {
    fn track_path(&self) -> String {
        if self.has_track {
            format!("/com/beatleader/replay/track/{}", self.track)
        } else {
            "/org/mpris/MediaPlayer2/TrackList/NoTrack".into()
        }
    }

    /// The position now (µs): the last one given, run on by the rate while playing.
    fn position(&self) -> i64 {
        let run = match (self.playing, self.position_at) {
            (true, Some(at)) => (at.elapsed().as_secs_f64() * self.rate * 1e6) as i64,
            _ => 0,
        };
        (self.position_us + run).clamp(0, self.length_us.max(0).max(self.position_us))
    }

    fn status(&self) -> &'static str {
        if !self.has_track {
            "Stopped"
        } else if self.playing {
            "Playing"
        } else {
            "Paused"
        }
    }

    fn metadata(&self) -> HashMap<String, OwnedValue> {
        let mut m = HashMap::new();
        let mut put = |k: &str, v: Value<'_>| {
            if let Ok(o) = OwnedValue::try_from(v) {
                m.insert(k.to_owned(), o);
            }
        };
        if let Ok(p) = ObjectPath::try_from(self.track_path()) {
            put("mpris:trackid", Value::from(p));
        }
        if self.has_track {
            put("xesam:title", Value::from(self.title.clone()));
            put(
                "xesam:artist",
                Value::from(if self.artist.is_empty() {
                    Vec::<String>::new()
                } else {
                    vec![self.artist.clone()]
                }),
            );
            put("xesam:album", Value::from(self.album.clone()));
            if self.length_us > 0 {
                put("mpris:length", Value::from(self.length_us));
            }
            if let Some(u) = &self.art_url {
                put("mpris:artUrl", Value::from(u.clone()));
            }
        }
        m
    }
}

struct Root;

#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {}
    fn quit(&self) {}
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn identity(&self) -> String {
        "BeatLeader Replays".into()
    }
    #[zbus(property)]
    fn desktop_entry(&self) -> String {
        "com.beatleader.replay".into()
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        Vec::new()
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
}

struct Player {
    tx: Sender<Command>,
    shared: Arc<Mutex<Shared>>,
}

impl Player {
    fn playing(&self) -> bool {
        self.shared.lock().map(|s| s.playing).unwrap_or(false)
    }

    fn send(&self, c: Command) {
        let _ = self.tx.send(c);
    }
}

#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl Player {
    fn play_pause(&self) {
        self.send(Command::TogglePlay);
    }
    fn play(&self) {
        if !self.playing() {
            self.send(Command::TogglePlay);
        }
    }
    fn pause(&self) {
        if self.playing() {
            self.send(Command::TogglePlay);
        }
    }
    fn stop(&self) {
        self.pause();
    }
    fn next(&self) {
        self.send(Command::Next);
    }
    fn previous(&self) {
        self.send(Command::Previous);
    }
    fn seek(&self, offset: i64) {
        let at = self.shared.lock().map(|s| s.position()).unwrap_or(0);
        self.send(Command::SeekTo(((at + offset).max(0)) as f64 / 1e6));
    }
    fn set_position(&self, track_id: ObjectPath<'_>, position: i64) {
        let current = self
            .shared
            .lock()
            .map(|s| s.track_path())
            .unwrap_or_default();
        if track_id.as_str() == current && position >= 0 {
            self.send(Command::SeekTo(position as f64 / 1e6));
        }
    }
    fn open_uri(&self, _uri: &str) {}

    #[zbus(property)]
    fn playback_status(&self) -> String {
        self.shared
            .lock()
            .map(|s| s.status())
            .unwrap_or("Stopped")
            .into()
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        self.shared
            .lock()
            .map(|s| if s.playing { s.rate } else { 1.0 })
            .unwrap_or(1.0)
    }
    #[zbus(property)]
    fn set_rate(&mut self, _rate: f64) {}
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        0.0
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        2.0
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        self.shared.lock().map(|s| s.metadata()).unwrap_or_default()
    }
    #[zbus(property)]
    fn volume(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn set_volume(&mut self, _volume: f64) {}
    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        self.shared.lock().map(|s| s.position()).unwrap_or(0)
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        self.shared.lock().map(|s| s.has_track).unwrap_or(false)
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        self.shared.lock().map(|s| s.has_track).unwrap_or(false)
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.shared.lock().map(|s| s.has_track).unwrap_or(false)
    }
    #[zbus(property(emits_changed_signal = "const"))]
    fn can_control(&self) -> bool {
        true
    }
}

pub struct Mpris {
    conn: zbus::blocking::Connection,
    shared: Arc<Mutex<Shared>>,
    pub name: String,
}

pub fn open(_window: &winit::window::Window, tx: Sender<Command>) -> Result<Mpris, String> {
    let shared = Arc::new(Mutex::new(Shared {
        rate: 1.0,
        ..Shared::default()
    }));
    let e = |e: zbus::Error| format!("MPRIS: {e}");
    let conn = zbus::blocking::connection::Builder::session()
        .map_err(e)?
        .serve_at(PATH, Root)
        .map_err(e)?
        .serve_at(
            PATH,
            Player {
                tx,
                shared: shared.clone(),
            },
        )
        .map_err(e)?
        .build()
        .map_err(e)?;
    let name = match conn.request_name(BASE_NAME) {
        Ok(()) => BASE_NAME.to_owned(),
        Err(_) => {
            let n = format!("{BASE_NAME}.instance{}", std::process::id());
            conn.request_name(n.as_str()).map_err(e)?;
            n
        }
    };
    println!(
        "{}",
        serde_json::json!({"event": "mpris", "name": name, "path": PATH, "unique": conn.unique_name().map(|u| u.as_str().to_owned())})
    );
    Ok(Mpris { conn, shared, name })
}

/// PropertiesChanged on the Player interface with these properties' current values.
fn changed(m: &Mpris, props: &[&str]) {
    let Ok(s) = m.shared.lock() else { return };
    let mut body: HashMap<&str, Value<'_>> = HashMap::new();
    for &p in props {
        let v = match p {
            "PlaybackStatus" => Value::from(s.status()),
            "Rate" => Value::from(if s.playing { s.rate } else { 1.0 }),
            "Metadata" => Value::from(s.metadata()),
            "CanPlay" | "CanPause" | "CanSeek" => Value::from(s.has_track),
            _ => continue,
        };
        body.insert(p, v);
    }
    drop(s);
    if let Err(e) = m.conn.emit_signal(
        None::<&str>,
        PATH,
        "org.freedesktop.DBus.Properties",
        "PropertiesChanged",
        &(PLAYER, body, Vec::<&str>::new()),
    ) {
        eprintln!("MPRIS: {e}");
    }
}

/// The cover for mpris:artUrl, written over the cache folder's mpris-cover.<kind>.
fn cover_file(bytes: &[u8]) -> Result<String, String> {
    let kind = if bytes.starts_with(&[0xff, 0xd8]) {
        "jpg"
    } else if bytes.starts_with(b"\x89PNG") {
        "png"
    } else if bytes.starts_with(b"GIF8") {
        "gif"
    } else if bytes.len() > 12 && &bytes[8..12] == b"WEBP" {
        "webp"
    } else {
        "img"
    };
    let dir = crate::platform::user_dirs()
        .cache
        .ok_or("no cache folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("mpris-cover.{kind}"));
    std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(crate::platform::file_uri(&path))
}

pub fn metadata(m: &Mpris, s: &State) -> Result<String, String> {
    let art = s
        .cover
        .as_ref()
        .filter(|b| !b.is_empty())
        .map(|b| cover_file(b));
    let cover = match &art {
        Some(Ok(u)) => format!("set {u}"),
        Some(Err(e)) => format!("error: {e}"),
        None => "none".into(),
    };
    if let Ok(mut sh) = m.shared.lock() {
        sh.has_track = true;
        sh.track += 1;
        sh.title = s.title.clone();
        sh.artist = s.artist.clone();
        sh.album = s.album.clone();
        sh.art_url = art.and_then(Result::ok);
    }
    changed(
        m,
        &[
            "Metadata",
            "CanPlay",
            "CanPause",
            "CanSeek",
            "PlaybackStatus",
        ],
    );
    Ok(cover)
}

pub fn clear(m: &Mpris) -> Result<(), String> {
    if let Ok(mut sh) = m.shared.lock() {
        *sh = Shared {
            rate: 1.0,
            track: sh.track,
            ..Shared::default()
        };
    }
    changed(
        m,
        &[
            "Metadata",
            "CanPlay",
            "CanPause",
            "CanSeek",
            "PlaybackStatus",
        ],
    );
    Ok(())
}

pub fn status(m: &Mpris, playing: bool, speed: f64) -> Result<(), String> {
    if let Ok(mut sh) = m.shared.lock() {
        // the position carried to now under the old state
        sh.position_us = sh.position();
        sh.position_at = Some(std::time::Instant::now());
        sh.playing = playing;
        sh.rate = speed.max(0.0);
    }
    changed(m, &["PlaybackStatus", "Rate"]);
    Ok(())
}

pub fn timeline(m: &Mpris, t: f64, duration: f64) -> Result<(), String> {
    let mut seeked = None;
    let mut length = false;
    if let Ok(mut sh) = m.shared.lock() {
        let us = (t.max(0.0) * 1e6) as i64;
        let dur = (duration.max(0.0) * 1e6) as i64;
        length = dur != sh.length_us;
        // a jump of over a second from where the position ran to: Seeked
        if (sh.position() - us).abs() > 1_000_000 {
            seeked = Some(us);
        }
        sh.length_us = dur;
        sh.position_us = us;
        sh.position_at = Some(std::time::Instant::now());
    }
    if length {
        changed(m, &["Metadata"]);
    }
    if let Some(p) = seeked {
        if let Err(e) = m
            .conn
            .emit_signal(None::<&str>, PATH, PLAYER, "Seeked", &(p,))
        {
            eprintln!("MPRIS: {e}");
        }
    }
    Ok(())
}
