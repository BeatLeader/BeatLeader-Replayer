use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use zbus::zvariant::{ObjectPath, OwnedValue, Value};

use crate::platform::media_controls::{Command, State};

const PATH: &str = "/org/mpris/MediaPlayer2";
const BASE_NAME: &str = "org.mpris.MediaPlayer2.beatleader_replays";
const PLAYER_INTERFACE: &str = "org.mpris.MediaPlayer2.Player";
const MICROSECONDS_PER_SECOND: f64 = 1e6;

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
    position_at: Option<Instant>,
    rate: f64,
    track: u64,
}

impl Shared {
    fn stopped(track: u64) -> Shared {
        Shared {
            rate: 1.0,
            track,
            ..Shared::default()
        }
    }

    fn track_path(&self) -> String {
        if self.has_track {
            format!("/com/beatleader/replay/track/{}", self.track)
        } else {
            "/org/mpris/MediaPlayer2/TrackList/NoTrack".into()
        }
    }

    /// The last position given, run on by the rate while playing.
    fn position(&self) -> i64 {
        let run = match (self.playing, self.position_at) {
            (true, Some(at)) => {
                (at.elapsed().as_secs_f64() * self.rate * MICROSECONDS_PER_SECOND) as i64
            }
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

    fn rate(&self) -> f64 {
        if self.playing {
            self.rate
        } else {
            1.0
        }
    }

    fn metadata(&self) -> HashMap<String, OwnedValue> {
        let mut metadata = HashMap::new();
        let mut put = |key: &str, value: Value<'_>| {
            if let Ok(owned) = OwnedValue::try_from(value) {
                metadata.insert(key.to_owned(), owned);
            }
        };
        if let Ok(path) = ObjectPath::try_from(self.track_path()) {
            put("mpris:trackid", Value::from(path));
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
            if let Some(url) = &self.art_url {
                put("mpris:artUrl", Value::from(url.clone()));
            }
        }
        metadata
    }
}

#[derive(Clone, Copy)]
enum Property {
    PlaybackStatus,
    Rate,
    Metadata,
    CanPlay,
    CanPause,
    CanSeek,
}

impl Property {
    const TRACK: [Property; 5] = [
        Property::Metadata,
        Property::CanPlay,
        Property::CanPause,
        Property::CanSeek,
        Property::PlaybackStatus,
    ];

    fn name(self) -> &'static str {
        match self {
            Property::PlaybackStatus => "PlaybackStatus",
            Property::Rate => "Rate",
            Property::Metadata => "Metadata",
            Property::CanPlay => "CanPlay",
            Property::CanPause => "CanPause",
            Property::CanSeek => "CanSeek",
        }
    }

    fn value(self, shared: &Shared) -> Value<'static> {
        match self {
            Property::PlaybackStatus => Value::from(shared.status()),
            Property::Rate => Value::from(shared.rate()),
            Property::Metadata => Value::from(shared.metadata()),
            Property::CanPlay | Property::CanPause | Property::CanSeek => {
                Value::from(shared.has_track)
            }
        }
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
        "Beat Saber Replayer".into()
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
    commands: Sender<Command>,
    shared: Arc<Mutex<Shared>>,
}

impl Player {
    fn playing(&self) -> bool {
        self.shared.lock().map(|s| s.playing).unwrap_or(false)
    }

    fn has_track(&self) -> bool {
        self.shared.lock().map(|s| s.has_track).unwrap_or(false)
    }

    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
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
        self.send(Command::SeekTo(
            (at + offset).max(0) as f64 / MICROSECONDS_PER_SECOND,
        ));
    }
    fn set_position(&self, track_id: ObjectPath<'_>, position: i64) {
        let current = self
            .shared
            .lock()
            .map(|s| s.track_path())
            .unwrap_or_default();
        if track_id.as_str() == current && position >= 0 {
            self.send(Command::SeekTo(position as f64 / MICROSECONDS_PER_SECOND));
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
        self.shared.lock().map(|s| s.rate()).unwrap_or(1.0)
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
        self.has_track()
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        self.has_track()
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.has_track()
    }
    #[zbus(property(emits_changed_signal = "const"))]
    fn can_control(&self) -> bool {
        true
    }
}

pub(crate) struct MediaControls {
    connection: zbus::blocking::Connection,
    shared: Arc<Mutex<Shared>>,
    bus_name: String,
}

impl MediaControls {
    pub(crate) fn open(
        _window: &winit::window::Window,
        commands: Sender<Command>,
    ) -> Result<MediaControls, String> {
        let shared = Arc::new(Mutex::new(Shared::stopped(0)));
        let error = |e: zbus::Error| format!("MPRIS: {e}");
        let connection = zbus::blocking::connection::Builder::session()
            .map_err(error)?
            .serve_at(PATH, Root)
            .map_err(error)?
            .serve_at(
                PATH,
                Player {
                    commands,
                    shared: shared.clone(),
                },
            )
            .map_err(error)?
            .build()
            .map_err(error)?;
        let bus_name = match connection.request_name(BASE_NAME) {
            Ok(()) => BASE_NAME.to_owned(),
            Err(_) => {
                let name = format!("{BASE_NAME}.instance{}", std::process::id());
                connection.request_name(name.as_str()).map_err(error)?;
                name
            }
        };
        println!(
            "{}",
            serde_json::json!({"event": "mpris", "name": bus_name, "path": PATH, "unique": connection.unique_name().map(|u| u.as_str().to_owned())})
        );
        Ok(MediaControls {
            connection,
            shared,
            bus_name,
        })
    }

    fn properties_changed(&self, properties: &[Property]) {
        let Ok(shared) = self.shared.lock() else {
            return;
        };
        let body: HashMap<&str, Value<'_>> = properties
            .iter()
            .map(|p| (p.name(), p.value(&shared)))
            .collect();
        drop(shared);
        if let Err(e) = self.connection.emit_signal(
            None::<&str>,
            PATH,
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            &(PLAYER_INTERFACE, body, Vec::<&str>::new()),
        ) {
            eprintln!("MPRIS: {e}");
        }
    }

    pub(crate) fn show(&self, state: &State) -> Result<String, String> {
        let art = state
            .cover
            .as_ref()
            .filter(|b| !b.is_empty())
            .map(|b| cover_file(b));
        let cover = match &art {
            Some(Ok(url)) => format!("set {url}"),
            Some(Err(e)) => format!("error: {e}"),
            None => "none".into(),
        };
        if let Ok(mut shared) = self.shared.lock() {
            shared.has_track = true;
            shared.track += 1;
            shared.title = state.title.clone();
            shared.artist = state.artist.clone();
            shared.album = state.album.clone();
            shared.art_url = art.and_then(Result::ok);
        }
        self.properties_changed(&Property::TRACK);
        Ok(cover)
    }

    pub(crate) fn clear(&self) {
        if let Ok(mut shared) = self.shared.lock() {
            *shared = Shared::stopped(shared.track);
        }
        self.properties_changed(&Property::TRACK);
    }

    pub(crate) fn set_playing(&self, playing: bool, speed: f64) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.position_us = shared.position();
            shared.position_at = Some(Instant::now());
            shared.playing = playing;
            shared.rate = speed.max(0.0);
        }
        self.properties_changed(&[Property::PlaybackStatus, Property::Rate]);
    }

    pub(crate) fn set_timeline(&self, time: f64, duration: f64) {
        let mut seeked_to = None;
        let mut length_changed = false;
        if let Ok(mut shared) = self.shared.lock() {
            let position_us = (time.max(0.0) * MICROSECONDS_PER_SECOND) as i64;
            let length_us = (duration.max(0.0) * MICROSECONDS_PER_SECOND) as i64;
            length_changed = length_us != shared.length_us;
            if (shared.position() - position_us).abs() > 1_000_000 {
                seeked_to = Some(position_us);
            }
            shared.length_us = length_us;
            shared.position_us = position_us;
            shared.position_at = Some(Instant::now());
        }
        if length_changed {
            self.properties_changed(&[Property::Metadata]);
        }
        if let Some(position) = seeked_to {
            if let Err(e) = self.connection.emit_signal(
                None::<&str>,
                PATH,
                PLAYER_INTERFACE,
                "Seeked",
                &(position,),
            ) {
                eprintln!("MPRIS: {e}");
            }
        }
    }

    pub(crate) fn readback(&self) -> Option<serde_json::Value> {
        Some(serde_json::json!({"bus": self.bus_name}))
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
    let dir = super::user_dirs().cache.ok_or("no cache folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("mpris-cover.{kind}"));
    std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(super::file_uri::file_uri(&path))
}
